extern crate alloc;
use alloc::{string::String, vec::Vec};

use hashbrown::HashSet;

use crate::component::Component;
use crate::event::{self, Event, EventCache, EventInput};
use crate::log_debug;
use crate::node::Node;
use crate::time::Instant;
use crate::trace_span;
use crate::{Dirty, NodeId, base_types::*, input::*};

mod focus_helpers;
use focus_helpers::FocusContext;

#[cfg(feature = "std_cpu")]
mod softbuffer_draw_target;

#[cfg(single_thread_ui)]
mod single_thread_ui;
#[cfg(all(single_thread_ui, not(feature = "std")))]
pub use single_thread_ui::*;
#[cfg(std_cpu_macos)]
pub type UI<A> = single_thread_ui::UI<
    A,
    softbuffer_draw_target::SoftBufferDrawTarget,
    embedded_graphics::pixelcolor::Rgb888,
    softbuffer::SoftBufferError,
>;

#[cfg(multi_thread_ui)]
mod multi_thread_ui;
#[cfg(multi_thread_ui)]
pub use multi_thread_ui::*;

pub(crate) trait LemnaUI {
    fn draw(&mut self);

    fn render(&mut self);

    fn add_font(&mut self, name: String, bytes: &'static [u8]) -> Result<(), &'static str>;

    fn with_node<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut Node) -> R;

    fn set_node_dirty(&mut self, dirty: Dirty);

    fn apply_event_results<T: EventInput>(&mut self, event: &Event<T>) {
        self.set_node_dirty(event.dirty);
        if event.ignored {
            self.event_cache().ignored = true;
        }
    }

    fn event_cache(&mut self) -> &mut EventCache;
    fn resize(&mut self) {}
    fn exit(&mut self);

    fn focus_stack(&self) -> Vec<NodeId>;
    fn active_focus(&self) -> NodeId;
    fn set_focus(&mut self, focus: Option<NodeId>, event_stack: &[NodeId]);

    #[allow(dead_code)]
    fn get_reference(&self, reference: &str) -> Option<NodeId>;

    /// Execute a closure with a FocusContext, which provides access to focus-related operations.
    /// This is the bridge between the trait-based API and the FocusContext helper.
    fn with_focus_context<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut FocusContext) -> R;

    fn root_id(&mut self) -> NodeId {
        self.with_node(|node| node.id)
    }

    /// Calls [`Component#update`][Component#method.update] with `msg` on the root Node of the application. This will always trigger a redraw.
    fn update(&mut self, msg: crate::Message) {
        self.with_node(|node| node.component.update(msg));
        self.set_node_dirty(Dirty::Full);
    }

    /// Calls the equivalent of [`state_mut`][crate::state_component_impl] on the root Node of the application, and passes it as an arg to given closure `f`.
    fn state_mut<S, F>(&mut self, f: F)
    where
        F: Fn(&mut S),
        S: 'static,
    {
        let mut dirty = Dirty::No;
        {
            self.with_node(|node| {
                if let Some(mut state) = node.component.take_state() {
                    if let Some(s) = state.as_mut().downcast_mut::<S>() {
                        f(s);
                    }
                    node.component.replace_state(state);
                    dirty = Dirty::Full;
                }
            });
        }
        self.set_node_dirty(dirty);
    }

    fn send_blur_event(
        &mut self,
        suppress_scroll_to: bool,
        previously_focused_nodes: &mut HashSet<NodeId>,
    ) -> Event<event::Blur> {
        self.with_focus_context(|ctx| {
            ctx.send_blur_event(suppress_scroll_to, previously_focused_nodes)
        })
    }

    fn send_focus_event(
        &mut self,
        suppress_scroll_to: bool,
        previously_focused_nodes: &mut HashSet<NodeId>,
    ) {
        self.with_focus_context(|ctx| {
            ctx.send_focus_event(suppress_scroll_to, previously_focused_nodes);
        });
    }

    fn blur<T: EventInput>(&mut self, event: &Event<T>, suppress_scroll_to: bool) {
        if event.suppress_passive_focus_change {
            return;
        }
        let mut previously_focused_nodes = HashSet::new();
        #[cfg(debug_assertions)]
        log_debug!("blurring due to click (will not trigger scroll)");
        self.do_blur(event, suppress_scroll_to, &mut previously_focused_nodes);
    }

    fn do_blur<T: EventInput>(
        &mut self,
        event: &Event<T>,
        suppress_scroll_to: bool,
        previously_focused_nodes: &mut HashSet<NodeId>,
    ) {
        let blur_event = self.send_blur_event(suppress_scroll_to, previously_focused_nodes);
        // Blur means we're removing focus, pass None, and remove the last element from the event stack
        let event_stack = if let Some(blur_node) = event.blur {
            // If the blur was explicitly set, truncate the stack to the node before the blur node
            if let Some(blur_index) = event.stack.iter().position(|n| *n == blur_node) {
                &event.stack[..blur_index]
            } else {
                // Or, if the blur node is not in the stack, truncate to the last node
                &event.stack[..event.stack.len() - 1]
            }
        } else {
            // Or, if the blur was not explicitly set, use the entire stack
            &event.stack[..]
        };
        #[cfg(debug_assertions)]
        log_debug!(
            "blurring due to event: {:?}, new stack: {:?}",
            event,
            event_stack
        );
        self.set_focus(None, event_stack);
        #[cfg(debug_assertions)]
        log_debug!("new focus: {}", self.active_focus());

        // Always send a focus event (even if the focus didn't change) because we have sent a blur event which may have triggered a focus change
        self.send_focus_event(blur_event.suppress_scroll_to, previously_focused_nodes);
    }

    fn handle_focus_or_blur<T: EventInput>(
        &mut self,
        event: &Event<T>,
        previously_focused_nodes: &mut HashSet<NodeId>,
    ) {
        if event.focus.is_none() {
            self.do_blur(event, event.suppress_scroll_to, previously_focused_nodes);
        } else if event.focus != Some(event.initial_focus) {
            #[cfg(debug_assertions)]
            log_debug!("focus changed due to event: {:?}", event);
            // First blur the old focus
            let blur_event =
                self.send_blur_event(event.suppress_scroll_to, previously_focused_nodes);

            // Then set the new focus
            let focus_node = event.focus.unwrap_or(self.root_id());
            self.set_focus(Some(focus_node), &event.stack);
            self.send_focus_event(blur_event.suppress_scroll_to, previously_focused_nodes);
        }
    }

    fn handle_event<T: EventInput, F>(
        &mut self,
        handler: F,
        event: &mut Event<T>,
        target: Option<u64>,
    ) where
        F: Fn(&mut Node, &mut Event<T>),
    {
        event.target = target;
        self.with_node(|node| handler(node, event));
        let mut previously_focused_nodes = HashSet::new();
        self.handle_focus_or_blur(event, &mut previously_focused_nodes);
        self.apply_event_results(event);
        self.handle_event_signals(event, &mut previously_focused_nodes);
    }

    fn handle_event_without_focus<T: EventInput, F>(
        &mut self,
        handler: F,
        event: &mut Event<T>,
        target: Option<u64>,
    ) where
        F: Fn(&mut Node, &mut Event<T>),
    {
        event.target = target;
        self.with_node(|node| handler(node, event));
        self.apply_event_results(event);
        let mut previously_focused_nodes = HashSet::new();
        self.handle_event_signals(event, &mut previously_focused_nodes);
    }

    // We need to track previously_focused_nodes so that we don't wind up in an infinite loop
    fn handle_event_signals<T: EventInput>(
        &mut self,
        event: &Event<T>,
        previously_focused_nodes: &mut HashSet<NodeId>,
    ) {
        if event.signals.signals.is_empty() {
            return;
        }
        self.with_focus_context(|ctx| {
            ctx.handle_event_signals(event, previously_focused_nodes);
        });
    }

    /// Handle [`Input`]s coming from the [`Window`] backend.
    ///
    /// Returns `true` if the input was handled, or `false` if a component marked it as ignored
    /// via [`Event::ignored`].
    fn handle_input(&mut self, input: &Input) -> bool {
        trace_span!("UI::handle_input", {
            self.event_cache().ignored = false;
            // if self.node.is_none() || self.renderer.is_none() {
            //     // If there is no node, the event has happened after exiting
            //     // For some reason checking for both works better, even though they're unset at the same time?
            //     return;
            // }
            match input {
                Input::Resize => {
                    self.resize();
                }
                Input::Motion(Motion::Mouse { x, y }) => {
                    let pos = Point::new(*x, *y) * self.event_cache().scale_factor;

                    if let Some(button) = self.event_cache().mouse_button_held() {
                        if self.event_cache().drag_started.is_none() {
                            self.event_cache().drag_started =
                                Some(self.event_cache().mouse_position);
                        }

                        let drag_start = self.event_cache().drag_started.unwrap();

                        if self.event_cache().drag_button.is_none()
                            && ((drag_start.x - pos.x).abs() > event::DRAG_THRESHOLD
                                || (drag_start.y - pos.y).abs() > event::DRAG_THRESHOLD)
                        {
                            self.event_cache().drag_button = Some(button);
                            let focus = self.active_focus();
                            let mut drag_start_event =
                                Event::new(event::DragStart { button }, self.event_cache(), focus);
                            drag_start_event.mouse_position =
                                self.event_cache().drag_started.unwrap();
                            self.handle_event(Node::drag_start, &mut drag_start_event, None);
                            self.event_cache().drag_target = drag_start_event.target;
                        }
                    }

                    self.event_cache().mouse_position = pos;
                    let focus = self.active_focus();
                    let mut motion_event =
                        Event::new(event::MouseMotion, self.event_cache(), focus);
                    self.handle_event_without_focus(Node::mouse_motion, &mut motion_event, None);

                    let held_button = self.event_cache().mouse_button_held();
                    if held_button.is_some() && self.event_cache().drag_button.is_some() {
                        let mut drag_event = Event::new(
                            event::Drag {
                                button: held_button.unwrap(),
                                start_pos: self.event_cache().drag_started.unwrap(),
                            },
                            self.event_cache(),
                            focus,
                        );
                        let target = self.event_cache().drag_target;
                        self.handle_event_without_focus(Node::drag, &mut drag_event, target);
                    } else if motion_event.target != self.event_cache().mouse_over {
                        if self.event_cache().mouse_over.is_some() {
                            let mut leave_event =
                                Event::new(event::MouseLeave, self.event_cache(), focus);
                            let target = self.event_cache().mouse_over;
                            self.handle_event(Node::mouse_leave, &mut leave_event, target);
                        }
                        if motion_event.target.is_some() {
                            let mut enter_event =
                                Event::new(event::MouseEnter, self.event_cache(), focus);
                            self.handle_event(
                                Node::mouse_enter,
                                &mut enter_event,
                                motion_event.target,
                            );
                        }
                        self.event_cache().mouse_over = motion_event.target;
                    }
                }
                Input::Motion(Motion::Scroll { x, y }) => {
                    let focus = self.active_focus();
                    let mut event = Event::new(
                        event::Scroll {
                            x: *x * self.event_cache().scale_factor,
                            y: *y * self.event_cache().scale_factor,
                        },
                        self.event_cache(),
                        focus,
                    );
                    self.handle_event_without_focus(Node::scroll, &mut event, None);
                }
                Input::Press(Button::Mouse(b)) => {
                    self.event_cache().mouse_down(*b);
                    let focus = self.active_focus();
                    let mut event =
                        Event::new(event::MouseDown { button: *b }, self.event_cache(), focus);
                    self.handle_event(Node::mouse_down, &mut event, None);
                    self.event_cache().mouse_down_target = event.target;
                    self.event_cache().mouse_down_button = Some(*b);
                }
                Input::Release(Button::Mouse(b)) => {
                    let press_target = if self.event_cache().mouse_down_button == Some(*b) {
                        self.event_cache().mouse_down_target
                    } else {
                        None
                    };
                    let focus = self.active_focus();
                    let mut event =
                        Event::new(event::MouseUp { button: *b }, self.event_cache(), focus);
                    self.handle_event(Node::mouse_up, &mut event, press_target);
                    let suppress_passive_focus_change = event.suppress_passive_focus_change;

                    let mut is_double_click = false;
                    // Double clicking
                    if b == &MouseButton::Left {
                        if self.event_cache().last_mouse_click.elapsed().as_millis()
                            < event::DOUBLE_CLICK_INTERVAL_MS
                            && self
                                .event_cache()
                                .last_mouse_click_position
                                .dist(self.event_cache().mouse_position)
                                < event::DOUBLE_CLICK_MAX_DIST
                        {
                            is_double_click = true;
                        }
                        self.event_cache().last_mouse_click = Instant::now();
                        self.event_cache().last_mouse_click_position =
                            self.event_cache().mouse_position;
                    }

                    // End drag
                    if Some(*b) == self.event_cache().drag_button {
                        let drag_distance = self
                            .event_cache()
                            .drag_started
                            .unwrap()
                            .dist(self.event_cache().mouse_position);
                        if drag_distance < event::DRAG_CLICK_MAX_DIST {
                            // Send a Click event if the drag was quite short
                            // We send it before the drag end event, so that widgets can choose to ignore it
                            let focus = self.active_focus();
                            let mut click_event =
                                Event::new(event::Click { button: *b }, self.event_cache(), focus);
                            self.handle_event(Node::click, &mut click_event, press_target);
                        }

                        let focus = self.active_focus();
                        let mut drag_end_event = Event::new(
                            event::DragEnd {
                                button: *b,
                                start_pos: self.event_cache().drag_started.unwrap(),
                            },
                            self.event_cache(),
                            focus,
                        );
                        let target = self.event_cache().drag_target;
                        self.handle_event(Node::drag_end, &mut drag_end_event, target);

                        // Clean up event cache
                    } else if self.event_cache().is_mouse_button_held(*b) {
                        // Resolve click
                        let focus = self.active_focus();
                        if is_double_click {
                            let mut event = Event::new(
                                event::DoubleClick { button: *b },
                                self.event_cache(),
                                focus,
                            );
                            self.handle_event(Node::double_click, &mut event, press_target);
                            event.suppress_passive_focus_change |= suppress_passive_focus_change;
                            // Unfocus when clicking a thing not focused
                            if event.current_node_id != Some(self.active_focus())
                        // Ignore the root node, which is the default focus
                            && self.active_focus() != self.root_id()
                            {
                                // We don't want this to cause a scroll_to
                                self.blur(&event, true);
                            }
                        } else {
                            let mut event =
                                Event::new(event::Click { button: *b }, self.event_cache(), focus);
                            self.handle_event(Node::click, &mut event, press_target);
                            event.suppress_passive_focus_change |= suppress_passive_focus_change;
                            // Unfocus when clicking a thing not focused
                            if event.current_node_id != Some(self.active_focus())
                        // Ignore the root node, which is the default focus
                            && self.active_focus() != self.root_id()
                            {
                                // We don't want this to cause a scroll_to
                                self.blur(&event, true);
                            }
                        };
                    }
                    // Clean up cache state
                    self.event_cache().drag_started = None;
                    self.event_cache().drag_button = None;
                    self.event_cache().mouse_down_target = None;
                    self.event_cache().mouse_down_button = None;
                    self.event_cache().mouse_up(*b);
                }
                Input::Press(Button::Keyboard(k)) => {
                    let focus = self.active_focus();
                    let mut event =
                        Event::new(event::KeyDown { key: *k }, self.event_cache(), focus);
                    event.set_focus_stack(self.focus_stack());
                    self.handle_event(Node::key_down, &mut event, Some(focus));
                    // Update event cache for mod key state after handling the event: we can detect the first key down of a mod key by checking if it has been held yet
                    self.event_cache().key_down(*k);
                }
                Input::Release(Button::Keyboard(k)) => {
                    if self.event_cache().key_held(*k) {
                        self.event_cache().key_up(*k);
                        let focus = self.active_focus();
                        let mut event =
                            Event::new(event::KeyPress { key: *k }, self.event_cache(), focus);
                        event.set_focus_stack(self.focus_stack());
                        self.handle_event(Node::key_press, &mut event, Some(focus));
                    }

                    let focus = self.active_focus();
                    let mut event = Event::new(event::KeyUp { key: *k }, self.event_cache(), focus);
                    event.set_focus_stack(self.focus_stack());
                    self.handle_event(Node::key_up, &mut event, Some(focus));
                }
                Input::Text(s) => {
                    let mods = self.event_cache().modifiers_held;
                    if !mods.alt && !mods.ctrl && !mods.meta {
                        let focus = self.active_focus();
                        let mut event = Event::new(
                            event::TextEntry { text: s.clone() },
                            self.event_cache(),
                            focus,
                        );
                        event.set_focus_stack(self.focus_stack());
                        self.handle_event(Node::text_entry, &mut event, Some(focus));
                    }
                }
                Input::Focus(false) => {
                    self.event_cache().clear();
                    let focus = self.active_focus();
                    let mut event = Event::new(event::Blur, self.event_cache(), focus);
                    event.set_focus_stack(self.focus_stack());
                    self.with_node(|node| node.component.on_blur(&mut event));
                    self.apply_event_results(&event);
                }
                Input::Focus(true) => {
                    let focus = self.active_focus();
                    let mut event = Event::new(event::Focus, self.event_cache(), focus);
                    event.set_focus_stack(self.focus_stack());
                    self.with_node(|node| node.component.on_focus(&mut event));
                    self.apply_event_results(&event);
                }
                Input::Timer => {
                    let focus = self.active_focus();
                    let mut event = Event::new(event::Tick, self.event_cache(), focus);
                    self.with_node(|node| node.tick(&mut event));
                    let mut previously_focused_nodes = HashSet::new();
                    self.handle_focus_or_blur(&event, &mut previously_focused_nodes);
                    self.apply_event_results(&event);
                    self.handle_event_signals(&event, &mut previously_focused_nodes);
                    for custom_input in event.custom_inputs.drain(..) {
                        match custom_input.downcast_ref::<Input>() {
                            // If the custom input is an Input, handle it as a normal input event
                            Some(input) => {
                                if !self.handle_input(input) {
                                    self.event_cache().ignored = true;
                                }
                            }
                            None => {
                                let mut custom_input_event = Event::new(
                                    event::CustomInput { data: custom_input },
                                    self.event_cache(),
                                    focus,
                                );
                                custom_input_event.set_focus_stack(self.focus_stack());
                                self.handle_event(
                                    Node::custom_input,
                                    &mut custom_input_event,
                                    Some(focus),
                                );
                                self.apply_event_results(&custom_input_event);
                            }
                        }
                    }
                }
                Input::MouseLeaveWindow => {
                    if self.event_cache().mouse_over.is_some() {
                        let focus = self.active_focus();
                        let mut leave_event =
                            Event::new(event::MouseLeave, self.event_cache(), focus);
                        let target = self.event_cache().mouse_over;
                        self.handle_event(Node::mouse_leave, &mut leave_event, target);
                    }
                    if self.event_cache().drag_button.is_some() {
                        let focus = self.active_focus();
                        let mut drag_end_event = Event::new(
                            event::DragEnd {
                                button: self.event_cache().drag_button.unwrap(),
                                start_pos: self.event_cache().drag_started.unwrap(),
                            },
                            self.event_cache(),
                            focus,
                        );
                        drag_end_event.target = self.event_cache().drag_target;

                        self.event_cache().drag_started = None;
                        self.event_cache().drag_button = None;

                        self.handle_event_without_focus(Node::drag_end, &mut drag_end_event, None);
                    }
                    self.event_cache().clear();
                }
                Input::MouseEnterWindow => (),
                Input::Drag(drag) => match drag {
                    Drag::Start(data) => {
                        self.event_cache().drag_data.push(data.clone());
                    }
                    Drag::Dragging => {
                        let focus = self.active_focus();
                        let mut drag_event =
                            Event::new(event::DragTarget, self.event_cache(), focus);
                        self.handle_event_without_focus(Node::drag_target, &mut drag_event, None);

                        if drag_event.target != self.event_cache().drag_target {
                            if self.event_cache().drag_target.is_some() {
                                let mut leave_event =
                                    Event::new(event::DragLeave, self.event_cache(), focus);
                                let target = self.event_cache().drag_target;
                                self.handle_event_without_focus(
                                    Node::drag_leave,
                                    &mut leave_event,
                                    target,
                                );
                            }
                            if drag_event.target.is_some() {
                                let mut enter_event = Event::new(
                                    event::DragEnter {
                                        data: self.event_cache().drag_data.clone(),
                                    },
                                    self.event_cache(),
                                    focus,
                                );
                                self.handle_event_without_focus(
                                    Node::drag_enter,
                                    &mut enter_event,
                                    drag_event.target,
                                );
                            }
                            self.event_cache().drag_target = drag_event.target;
                        }
                    }
                    Drag::End => {
                        if self.event_cache().drag_target.is_some() {
                            let focus = self.active_focus();
                            let mut leave_event =
                                Event::new(event::DragLeave, self.event_cache(), focus);
                            let target = self.event_cache().drag_target;
                            self.handle_event_without_focus(
                                Node::drag_leave,
                                &mut leave_event,
                                target,
                            );
                        }
                        self.event_cache().clear();
                    }
                    Drag::Drop(data) => {
                        let focus = self.active_focus();
                        let mut event = Event::new(
                            event::DragDrop { data: data.clone() },
                            self.event_cache(),
                            focus,
                        );
                        let target = self.event_cache().drag_target.or(Some(self.root_id()));
                        self.handle_event_without_focus(Node::drag_drop, &mut event, target);
                        self.event_cache().clear();
                    }
                },
                Input::Exit => {
                    self.exit();
                }
            }
            !self.event_cache().ignored
        })
    }
}

#[cfg(feature = "std")]
impl<A: Component + Default + Send + Sync + 'static> UI<A> {
    /// Signal to the draw thread that it may be time to draw a redraw the app.
    pub fn draw(&mut self) {
        LemnaUI::draw(self)
    }

    /// Signal to the render thread that it may be time to render a frame.
    pub fn render(&mut self) {
        LemnaUI::render(self)
    }

    /// Add a font to the font cache.
    pub fn add_font(&mut self, name: String, bytes: &'static [u8]) -> Result<(), &'static str> {
        LemnaUI::add_font(self, name, bytes)
    }

    /// Update the application with a message.
    pub fn update(&mut self, msg: crate::Message) {
        let _scope = crate::window::enter(&self.window);
        LemnaUI::update(self, msg)
    }

    /// Mutate application state.
    pub fn state_mut<S, F>(&mut self, f: F)
    where
        F: Fn(&mut S),
        S: 'static,
    {
        LemnaUI::state_mut(self, f)
    }

    /// Scale factor of this UI's window.
    pub fn scale_factor(&self) -> f32 {
        self.window.scale_factor()
    }

    /// Handle input events.
    ///
    /// Returns `true` if the input was handled, or `false` if a component marked it as ignored
    /// via [`Event::ignored`].
    pub fn handle_input(&mut self, input: &Input) -> bool {
        let _scope = crate::window::enter(&self.window);
        LemnaUI::handle_input(self, input)
    }
}

#[cfg(not(feature = "std"))]
impl<
    A: Component + Default + Send + Sync + 'static,
    D: embedded_graphics::draw_target::DrawTarget<Color = C, Error = E>,
    C: crate::render::RgbColor,
    E: core::fmt::Debug,
> UI<A, D, C, E>
{
    /// Signal to draw the app.
    pub fn draw(&mut self) {
        LemnaUI::draw(self)
    }

    /// Signal to render a frame.
    pub fn render(&mut self) {
        LemnaUI::render(self)
    }

    /// Add a font to the font cache.
    pub fn add_font(&mut self, name: String, bytes: &'static [u8]) -> Result<(), &'static str> {
        LemnaUI::add_font(self, name, bytes)
    }

    /// Update the application with a message.
    pub fn update(&mut self, msg: crate::Message) {
        let _scope = crate::window::enter(&self.window);
        LemnaUI::update(self, msg)
    }

    /// Mutate application state.
    pub fn state_mut<S, F>(&mut self, f: F)
    where
        F: Fn(&mut S),
        S: 'static,
    {
        LemnaUI::state_mut(self, f)
    }

    /// Scale factor of this UI's window.
    pub fn scale_factor(&self) -> f32 {
        self.window.scale_factor()
    }

    /// Handle input events.
    ///
    /// Returns `true` if the input was handled, or `false` if a component marked it as ignored
    /// via [`Event::ignored`].
    pub fn handle_input(&mut self, input: &Input) -> bool {
        let _scope = crate::window::enter(&self.window);
        LemnaUI::handle_input(self, input)
    }
}
