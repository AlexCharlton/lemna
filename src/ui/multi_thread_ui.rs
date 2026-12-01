use std::marker::PhantomData;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

use crossbeam_channel::{Receiver, Sender, unbounded};
use hashbrown::{HashMap, HashSet};

#[cfg(feature = "std_cpu")]
use super::softbuffer_draw_target::SoftBufferDrawTarget;
use crate::component::Component;
use crate::event::EventCache;
use crate::focus::FocusState;
use crate::layout::*;
use crate::log_info;
use crate::node::Node;
use crate::render::{ActiveRenderer, Renderer};
use crate::renderable::Caches;
use crate::trace_span;
use crate::window::Window;
use crate::{Dirty, NodeId, base_types::*};

/// `UI` is the main struct that holds the [`Window`], `Renderer` and [`Node`]s of an app.
/// It handles events and drawing+rendering.
/// You probably don't need to reference it directly, unless you're implementing a windowing backend.
///
/// Drawing (laying out [`Node`]s and assembling their [`Renderable`][crate::renderable::Renderable]s) and rendering
/// (painting the `Renderables` onto the `Window`'s frame) are performed in separate threads
/// from the handling of events/render requests. This prevents hanging when handling events
/// which could otherwise happen if rendering takes a while. Even though the wgpu rendering pipeline
/// itself is quite efficient, delays have been observed when fetching
/// the next frame in the swapchain after resizing on certain platforms.
///
/// Used for `wgpu_renderer`, and for `std_cpu` on non-macOS platforms (softbuffer surface is
/// created on the render thread). macOS `std_cpu` uses [`super::single_thread_ui`] instead.
///
/// This UI keeps its own window handle. Widget-facing window functions see that window while
/// this UI is handling an event or drawing.
pub struct UI<A: Component + Default + Send + Sync> {
    pub(super) window: Arc<dyn Window>,
    renderer: Arc<RwLock<Option<ActiveRenderer>>>,
    caches: Arc<RwLock<Caches>>,
    _render_thread: JoinHandle<()>,
    _draw_thread: JoinHandle<()>,
    render_channel: Sender<()>,
    draw_channel: Sender<()>,
    node: Arc<RwLock<Node>>,
    phantom_app: PhantomData<A>,
    references: Arc<RwLock<HashMap<String, u64>>>,
    focus_state: Arc<RwLock<FocusState>>,
    scale_factor: Arc<RwLock<f32>>,
    physical_size: Arc<RwLock<PixelSize>>,
    logical_size: Arc<RwLock<PixelSize>>,
    event_cache: EventCache,
    node_dirty: Arc<RwLock<Dirty>>,
}

impl<A: 'static + Component + Default + Send + Sync> super::LemnaUI for UI<A> {
    /// Signal to the draw thread that it may be time to draw a redraw the app.
    /// This performs three actions:
    /// - View, which calls [`view`][Component#method.view] on the root Component and then recursively across the children of the returned Node, thus recreating the Node graph. This does a number of sub tasks:
    ///   - State is transferred from the old graph to the new one, where possible. Some new Nodes will not have existed in the old graph.
    ///   - For net new Nodes (not present in the old graph), [`init`][Component#method.init] is called, and then a hash of input values is computed with [`props_hash`][Component#method.props_hash].
    ///   - For Nodes that existed in the old graph, [`props_hash`][Component#method.props_hash] is called on the new Component. If the new hash is not equal to the old one, then [`new_props`][Component#method.new_props] is called.
    /// - Layout, which calculates the positions and sizes all of the Nodes in the graph. See [`layout`][crate::layout] for how it interacts with the [`Component`] interface.
    /// - Render Nodes, which generates new [`Renderable`][crate::renderable::Renderable]s for each Node, or else recycles the previously generated ones. [`render_hash`][Component#method.render_hash] is called and compared to the old value -- if any -- to decide whether or not [`render`][Component#method.render] needs to be called.
    ///
    /// A draw will only occur if an event was handled that resulted in [`state_mut`][crate::state_component_impl] being called.
    fn draw(&mut self) {
        self.draw_channel.send(()).unwrap();
    }

    /// Signal to the render thread that it may be time to render a frame.
    /// A render will only occur if the draw thread has marked `frame_dirty` as true,
    /// which it will do after drawing. This thread does not interact with the user-facing API,
    /// just the [`Renderable`][crate::renderable::Renderable]s generated during [`draw`][UI#method.draw].
    fn render(&mut self) {
        self.render_channel.send(()).unwrap();
    }

    /// Add a font to the [`font_cache::FontCache`][crate::font_cache::FontCache]. The name provided is the name used to reference the font in a [`TextSegment`][crate::font_cache::TextSegment]. `bytes` are the bytes of a OpenType font, which must be held in static memory.
    fn add_font(&mut self, name: String, bytes: &'static [u8]) -> Result<(), &'static str> {
        self.caches.write().unwrap().font.add_font(name, bytes)
    }

    fn resize(&mut self) {
        let new_size = self.window.physical_size();
        if new_size.width != 0 && new_size.height != 0 {
            let scale_factor = self.window.scale_factor();
            *self.physical_size.write().unwrap() = new_size;
            *self.logical_size.write().unwrap() = self.window.logical_size();
            *self.scale_factor.write().unwrap() = scale_factor;
            self.event_cache.scale_factor = scale_factor;
            *self.node_dirty.write().unwrap() = Dirty::Full;
            self.window.redraw(); // Always redraw after resizing
        }
    }

    fn exit(&mut self) {
        let renderer = self.renderer.write().unwrap().take().unwrap();
        drop(renderer);
    }

    fn event_cache(&mut self) -> &mut EventCache {
        &mut self.event_cache
    }

    fn set_node_dirty(&mut self, dirty: Dirty) {
        if dirty != Dirty::No {
            *self.node_dirty.write().unwrap() += dirty;
        }
    }

    fn with_node<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut Node) -> R,
    {
        f(&mut self.node.write().unwrap())
    }

    fn focus_stack(&self) -> Vec<NodeId> {
        self.focus_state.read().unwrap().stack().to_vec()
    }

    fn active_focus(&self) -> NodeId {
        self.focus_state.read().unwrap().active()
    }

    fn set_focus(&mut self, node_id: Option<NodeId>, event_stack: &[NodeId]) {
        let root_id = self.with_node(|node| node.id);
        self.focus_state
            .write()
            .unwrap()
            .set_active(node_id, event_stack, root_id);
    }

    fn get_reference(&self, reference: &str) -> Option<NodeId> {
        self.references.read().unwrap().get(reference).cloned()
    }

    fn with_focus_context<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut super::FocusContext) -> R,
    {
        let scale_factor = *self.scale_factor.read().unwrap();
        let mut node = self.node.write().unwrap();
        let mut focus_state = self.focus_state.write().unwrap();
        let references = self.references.read().unwrap();

        let mut ctx =
            super::FocusContext::new(&mut node, &mut focus_state, &references, scale_factor);

        let result = f(&mut ctx);

        // Apply dirty state
        *self.node_dirty.write().unwrap() += ctx.dirty;

        result
    }
}

impl<A: 'static + Component + Default + Send + Sync> UI<A> {
    /// Create a new `UI`, given a [`Window`].
    pub fn new<W: Window + 'static>(window: W) -> Self {
        let window: Arc<dyn Window> = Arc::new(window);
        let scale_factor = Arc::new(RwLock::new(window.scale_factor()));
        // dbg!(scale_factor);
        let physical_size = Arc::new(RwLock::new(window.physical_size()));
        let logical_size = Arc::new(RwLock::new(window.logical_size()));
        log_info!(
            "New window with physical size {:?} client size {:?} and scale factor {:?}",
            physical_size,
            logical_size,
            scale_factor
        );
        trace_span!("UI::new", {
            let mut component = A::default();
            component.init();

            let renderer = Arc::new(RwLock::new(Some(ActiveRenderer::new(&window))));
            let event_cache = EventCache::new(window.scale_factor());

            // Root node
            let node = Arc::new(RwLock::new(Node::new(
                Box::new(component),
                0,
                Layout::default(),
            )));
            let frame_dirty = Arc::new(RwLock::new(false));
            let node_dirty = Arc::new(RwLock::new(Dirty::Full));
            let references = Arc::new(RwLock::new(HashMap::new()));
            let focus_state = Arc::new(RwLock::new(FocusState::default()));
            let caches = Arc::new(RwLock::new(Caches::default()));

            // Create a channel to speak to the renderer. Every time we send to this channel we want to trigger a render;
            let (render_channel, receiver) = unbounded::<()>();
            let render_thread = Self::render_thread(
                receiver,
                renderer.clone(),
                caches.clone(),
                node.clone(),
                physical_size.clone(),
                frame_dirty.clone(),
                window.clone(),
            );

            // Create a channel to speak to the drawer. Every time we send to this channel we want to trigger a draw;
            let (draw_channel, receiver) = unbounded::<()>();
            let draw_thread = Self::draw_thread(
                receiver,
                caches.clone(),
                node.clone(),
                logical_size.clone(),
                scale_factor.clone(),
                frame_dirty,
                node_dirty.clone(),
                references.clone(),
                focus_state.clone(),
                window.clone(),
            );

            Self {
                window,
                renderer,
                caches,
                render_channel,
                _render_thread: render_thread,
                draw_channel,
                _draw_thread: draw_thread,
                node,
                phantom_app: PhantomData,
                references,
                focus_state,
                scale_factor,
                physical_size,
                logical_size,
                event_cache,
                node_dirty,
            }
        })
    }

    #[allow(unused_variables)]
    fn render_thread(
        receiver: Receiver<()>,
        renderer: Arc<RwLock<Option<ActiveRenderer>>>,
        caches: Arc<RwLock<Caches>>,
        node: Arc<RwLock<Node>>,
        physical_size: Arc<RwLock<PixelSize>>,
        frame_dirty: Arc<RwLock<bool>>,
        window: Arc<dyn Window>,
    ) -> JoinHandle<()> {
        thread::spawn(move || {
            // Create softbuffer on this thread (valid on Win/Linux; macOS uses single_thread_ui).
            #[cfg(feature = "std_cpu")]
            let mut draw_target =
                SoftBufferDrawTarget::new(window.as_ref(), *physical_size.read().unwrap());

            for _ in receiver.iter() {
                if *frame_dirty.read().unwrap() {
                    trace_span!("UI::render", {
                        // Pull out size so it gets pulled into the renderer lock
                        let size = *physical_size.read().unwrap();
                        #[allow(unused_mut)]
                        let mut caches = caches.write().unwrap();

                        #[cfg(feature = "wgpu_renderer")]
                        let presented = renderer.write().unwrap().as_mut().unwrap().render(
                            &node.read().unwrap(),
                            &mut caches,
                            size,
                        );

                        #[cfg(feature = "std_cpu")]
                        let presented = {
                            draw_target.resize(size);
                            renderer.write().unwrap().as_mut().unwrap().render(
                                &mut draw_target,
                                &node.read().unwrap(),
                                &mut caches,
                                size,
                            );
                            true
                        };

                        // Keep dirty on failed present (e.g. Metal Occluded) so we retry.
                        if presented {
                            *frame_dirty.write().unwrap() = false;
                        }
                    });
                }
            }
        })
    }

    fn draw_thread(
        receiver: Receiver<()>,
        caches: Arc<RwLock<Caches>>,
        node: Arc<RwLock<Node>>,
        logical_size: Arc<RwLock<PixelSize>>,
        scale_factor: Arc<RwLock<f32>>,
        frame_dirty: Arc<RwLock<bool>>,
        node_dirty: Arc<RwLock<Dirty>>,
        references: Arc<RwLock<HashMap<String, u64>>>,
        focus_state: Arc<RwLock<FocusState>>,
        window: Arc<dyn Window>,
    ) -> JoinHandle<()> {
        thread::spawn(move || {
            for _ in receiver.iter() {
                let _scope = crate::window::enter(&window);
                if *node_dirty.read().unwrap() == Dirty::Full {
                    // Set the node to clean right away so that concurrent events can reset it to dirty
                    *node_dirty.write().unwrap() = Dirty::No;
                    trace_span!("UI::draw", {
                        let logical_size = *logical_size.read().unwrap();
                        let scale_factor = *scale_factor.read().unwrap();
                        let mut new = Node::new(
                            Box::<A>::default(),
                            0,
                            lay!(size: size!(logical_size.width as f32, logical_size.height as f32)),
                        );

                        {
                            let mut caches = caches.write().unwrap();

                            // We need to acquire a lock on the node once we `view` it, because we remove its state at this point
                            let mut old = node.write().unwrap();
                            let mut new_references = HashMap::new();
                            let mut all_nodes = HashSet::new();
                            let mut new_focus_state = FocusState::default();
                            let root_id = old.id;
                            trace_span!("Node::view", {
                                new.view(
                                    Some(&mut old),
                                    &mut new_references,
                                    &mut new_focus_state,
                                    &mut all_nodes,
                                    root_id, // Root node is the default focus
                                );
                            });

                            trace_span!("Node::layout", {
                                new.layout(&caches, scale_factor);
                            });

                            trace_span!("Node::update_focus", {
                                // Handle focus changes
                                // We layout first, since this may trigger ScrollTo Signals, which require the layout to be up-to-date
                                let prev_focus = focus_state.read().unwrap().active();

                                new_focus_state.inherit_active(
                                    &focus_state.read().unwrap(),
                                    &all_nodes,
                                    root_id,
                                );
                                if new_focus_state.active() != prev_focus {
                                    // Use FocusContext to handle blur/focus events with signal support
                                    let prev_focus = focus_state.read().unwrap();
                                    let mut focus_ctx = super::FocusContext::new(
                                        &mut new,
                                        &mut new_focus_state,
                                        &new_references,
                                        scale_factor,
                                    );
                                    focus_ctx.handle_focus_change(&prev_focus);
                                    *node_dirty.write().unwrap() += focus_ctx.dirty;
                                }
                                *references.write().unwrap() = new_references;
                                *focus_state.write().unwrap() = new_focus_state;
                            });

                            let do_render = trace_span!("Node::render", {
                                new.render(&mut caches, scale_factor)
                            });

                            *old = new;

                            if do_render {
                                window.redraw();
                            }
                            *frame_dirty.write().unwrap() = true;
                        }
                    });
                } else if *node_dirty.read().unwrap() == Dirty::RenderOnly {
                    // If the node is only render dirty, we don't need to re-compute it
                    *node_dirty.write().unwrap() = Dirty::No;

                    let mut caches = caches.write().unwrap();
                    let mut node = node.write().unwrap();
                    trace_span!("UI::draw", {
                        let scale_factor = *scale_factor.read().unwrap();
                        trace_span!("Node::reposition", {
                            node.reposition(scale_factor);
                        });

                        let do_render =
                            trace_span!("Node::render", { node.render(&mut caches, scale_factor) });

                        if do_render {
                            window.redraw();
                        }
                        *frame_dirty.write().unwrap() = true;
                    });
                }
            }
        })
    }
}
