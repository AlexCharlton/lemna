use lemna::{self, input::Key, style::HorizontalPosition, widgets, *};
use nice_plug::prelude::*;
use std::sync::Arc;

/// Keys on the top row of a US keyboard: `` ` 1 2 3 4 5 6 7 8 9 0 - ``
fn is_handled(key: Key) -> bool {
    matches!(
        key,
        Key::Backquote
            | Key::D0
            | Key::D1
            | Key::D2
            | Key::D3
            | Key::D4
            | Key::D5
            | Key::D6
            | Key::D7
            | Key::D8
            | Key::D9 // | Key::Space
    )
}

fn handled_label(key: Key) -> &'static str {
    match key {
        Key::Backquote => "`",
        Key::D1 => "1",
        Key::D2 => "2",
        Key::D3 => "3",
        Key::D4 => "4",
        Key::D5 => "5",
        Key::D6 => "6",
        Key::D7 => "7",
        Key::D8 => "8",
        Key::D9 => "9",
        Key::D0 => "0",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Space => " ",
        _ => unreachable!("not a top-row key"),
    }
}

#[derive(Debug, Default)]
pub struct AppState {
    last_key: Option<&'static str>,
}

#[component(State = "AppState")]
#[derive(Debug, Default)]
pub struct App {}

#[state_component_impl(AppState)]
impl lemna::Component for App {
    fn init(&mut self) {
        self.state = Some(AppState::default());
    }

    fn view(&self) -> Option<Node> {
        let label = match self.state_ref().last_key {
            Some(key) => format!("Last top-row key: {key}"),
            None => "Press a top-row key (` 1–0 - =)".to_string(),
        };

        Some(
            node!(
                widgets::Div::new().bg(Color::rgb(0.12, 0.14, 0.18)),
                [
                    size_pct: [100.0],
                    direction: Column,
                    padding: [24.0],
                    axis_alignment: Center,
                    cross_alignment: Center,
                ]
            )
            .push(node!(
                widgets::Text::new(txt!("Top-row keys are captured; all others pass through to the host."))
                    .style("h_alignment", HorizontalPosition::Center)
                    .style("color", Color::rgb(0.75, 0.78, 0.85))
                    .style("font_size", 14.0),
                [margin: [0.0, 0.0, 16.0, 0.0]]
            ))
            .push(node!(
                widgets::Text::new(txt!(label))
                    .style("h_alignment", HorizontalPosition::Center)
                    .style("color", Color::WHITE)
                    .style("font_size", 28.0),
            )),
        )
    }

    fn on_key_down(&mut self, event: &mut Event<event::KeyDown>) {
        if is_handled(event.input.key) {
            self.state_mut().last_key = Some(handled_label(event.input.key));
        } else {
            // Let the host receive keys we don't care about.
            event.ignored();
        }
    }

    fn on_key_up(&mut self, event: &mut Event<event::KeyUp>) {
        if !is_handled(event.input.key) {
            event.ignored();
        }
    }
}

#[derive(Default)]
pub struct KeysPlugin {
    params: Arc<KeysParams>,
}

#[derive(Params, Default)]
struct KeysParams {}

impl Plugin for KeysPlugin {
    const NAME: &'static str = "Lemna Keys";
    const VENDOR: &'static str = "ANC";
    const URL: &'static str = "https://github.com/AlexCharlton/lemna";
    const EMAIL: &'static str = "alex.n.charlton@gmail.com";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::None;

    type SysExMessage = ();
    type BackgroundTask = ();
    type Editor = lemna_nice_plug::LemnaEditor<App>;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        for slice in buffer.as_slice() {
            slice.fill(0.0);
        }
        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        lemna_nice_plug::create_lemna_editor::<App, _, _>(
            lemna_nice_plug::WindowOptions::new("Lemna Keys", (420, 200)).fonts(vec![(
                "noto sans regular".to_string(),
                ttf_noto_sans::REGULAR,
            )]),
            |_ctx, _ui| {},
            Vec::new,
        )
    }
}

impl ClapPlugin for KeysPlugin {
    const CLAP_ID: &'static str = "anc.lemna.examples.keys";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Captures top-row keys and ignores the rest");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Utility];
}

impl Vst3Plugin for KeysPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"ANC-Keys-Example";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nice_export_clap!(KeysPlugin);
nice_export_vst3!(KeysPlugin);
