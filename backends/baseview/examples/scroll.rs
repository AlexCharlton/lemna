use lemna::{style::HorizontalPosition, widgets::*, *};

#[derive(Debug, Default)]
pub struct App {}

impl lemna::Component for App {
    fn view(&self) -> Option<Node> {
        Some(
            node!(Div::new(), [wrap: true])
                .push(
                    node!(
                        Div::new().bg(Color::rgb(0.9, 0.9, 0.9)).scroll_y(),
                        [
                            size: [100, 200],
                            padding: [10],
                            margin: [10],
                            direction: Column,
                            axis_alignment: Stretch,
                            cross_alignment: Stretch,
                        ],
                    )
                    .push(node!(
                        Div::new().bg([1.0, 0.0, 0.0]),
                        [margin: [5], size: [Auto, 50]],
                    ))
                    .push(
                        node!(
                            Div::new().bg(Color::rgb(0.8, 0.8, 0.8)).scroll_y(),
                            [
                                size: [70, 200],
                                margin: [5],
                                direction: Column,
                                axis_alignment: Stretch,
                                cross_alignment: Stretch,
                            ],
                        )
                        .push(node!(
                            Div::new().bg([1.0, 0.0, 0.0]),
                            [margin: [5], size: [Auto, 50]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 0.5, 0.0]),
                            [margin: [5], size: [Auto, 50]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 50]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 50]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 0.0, 1.0]),
                            [margin: [5], size: [Auto, 50]],
                        )),
                    )
                    .push(node!(
                        Div::new().bg([1.0, 0.5, 0.0]),
                        [margin: [5], size: [Auto, 50]],
                    ))
                    .push(node!(
                        Div::new().bg([1.0, 1.0, 0.0]),
                        [margin: [5], size: [Auto, 50]],
                    ))
                    .push(node!(
                        Div::new().bg([0.0, 1.0, 0.0]),
                        [margin: [5], size: [Auto, 50]],
                    ))
                    .push(node!(
                        Div::new().bg([0.0, 0.0, 1.0]),
                        [margin: [5], size: [Auto, 50]],
                    )),
                )
                .push(
                    node!(
                        Div::new()
                            .bg(Color::rgb(0.9, 0.9, 0.9))
                            .scroll_x()
                            .scroll_y()
                            .style("y_bar_position", HorizontalPosition::Left),
                        [
                            size: [160, 300],
                            padding: [10],
                            margin: [10],
                            direction: Row,
                        ],
                    )
                    .push(
                        node!(
                            Div::new(),
                            [
                                direction: Column,
                                size: [100, Auto],
                                axis_alignment: Stretch,
                                cross_alignment: Stretch,
                            ],
                        )
                        .push(node!(
                            Div::new().bg([1.0, 0.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 0.5, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 0.0, 1.0]),
                            [margin: [5], size: [Auto, 80]],
                        )),
                    )
                    .push(
                        node!(
                            Div::new(),
                            [
                                direction: Column,
                                size: [100, Auto],
                                axis_alignment: Stretch,
                                cross_alignment: Stretch,
                            ],
                        )
                        .push(node!(
                            Div::new().bg([1.0, 0.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 0.5, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([1.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 1.0, 0.0]),
                            [margin: [5], size: [Auto, 80]],
                        ))
                        .push(node!(
                            Div::new().bg([0.0, 0.0, 1.0]),
                            [margin: [5], size: [Auto, 80]],
                        )),
                    ),
                ),
        )
    }
}

// App setup
fn main() {
    use simplelog::*;
    use tracing_subscriber::layer::SubscriberExt;

    println!("hello");
    let _ = WriteLogger::init(
        LevelFilter::Info,
        ConfigBuilder::new().build(),
        std::fs::File::create("example-scroll.log").unwrap(),
    );
    ::tracing::subscriber::set_global_default(
        tracing_subscriber::registry().with(tracing_tracy::TracyLayer::default()),
    )
    .expect("set tracy subscriber");

    lemna_baseview::Window::open_blocking::<App>(
        lemna_baseview::WindowOptions::new("Hello Scrolling", (800, 600)).resizable(false),
    );
    println!("bye");
}
