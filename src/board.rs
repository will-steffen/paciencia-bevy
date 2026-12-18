mod deal;
mod input;
mod layout;

use bevy::{prelude::*, window::PrimaryWindow};
use paciencia::game::{Action, Card, Game, MoveDestination, MoveSource, Rank, Suit};

use input::{
    BoardInteraction, DragPreview, Flight, History, Landing, position_drag_preview, update_pointer,
};
use layout::{BoardLayout, CARD_HEIGHT, CARD_WIDTH, Control, RestartChoice, VISIBLE_WASTE_CARDS};

const BACKDROP: Color = Color::srgb(0.022, 0.088, 0.072);
const FELT: Color = Color::srgb(0.049, 0.214, 0.166);
const RULE: Color = Color::srgb(0.22, 0.41, 0.33);
const CREAM: Color = Color::srgb(0.99, 0.96, 0.87);
const MUTED: Color = Color::srgb(0.74, 0.84, 0.76);
const GOLD: Color = Color::srgb(0.87, 0.72, 0.42);
const BLACK_INK: Color = Color::srgb(0.08, 0.15, 0.14);
const RED_INK: Color = Color::srgb(0.69, 0.15, 0.21);

pub struct BoardPlugin;

impl Plugin for BoardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(BACKDROP))
            .init_resource::<BoardInteraction>()
            .init_resource::<input::Pointer>()
            .init_resource::<History>()
            .init_resource::<deal::Transition>()
            .init_resource::<BoardLayout>()
            .add_systems(
                Startup,
                (setup_board, |mut history: ResMut<History>| {
                    history.prepare_next()
                }),
            )
            .add_systems(
                Update,
                (
                    update_pointer,
                    input::play_finish,
                    input::check_stuck,
                    fit_board,
                    deal::advance,
                    rebuild_board,
                    update_button_colors,
                    deal::animate,
                    position_drag_preview,
                    animate_cards,
                )
                    .chain(),
            );
    }
}

#[derive(Component)]
struct Board;

#[derive(Resource)]
struct BoardFonts {
    heading: Handle<Font>,
    mono: Handle<Font>,
}

fn setup_board(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
    commands.insert_resource(BoardFonts {
        heading: fonts.add(Font::from_bytes(
            include_bytes!("../assets/fonts/FiraSans-Bold.ttf").to_vec(),
        )),
        mono: fonts.add(Font::from_bytes(
            include_bytes!("../assets/fonts/FiraMono-Medium.ttf").to_vec(),
        )),
    });
    commands.spawn(Camera2d);
    commands
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|screen| {
            screen.spawn((
                Board,
                Node {
                    flex_shrink: 0.0,
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(20)),
                    ..default()
                },
                BorderColor::all(RULE),
                BackgroundColor(FELT),
            ));
        });
}

fn fit_board(
    window: Single<&Window, With<PrimaryWindow>>,
    mut board: Single<&mut Node, With<Board>>,
    mut layout: ResMut<BoardLayout>,
    mut scale: ResMut<UiScale>,
) {
    let viewport = window.size();
    #[cfg(target_os = "android")]
    let viewport = {
        // NativeActivity reports the visible rectangle in physical pixels.
        let density = window.scale_factor();
        let rect = bevy::android::ANDROID_APP.get().unwrap().content_rect();
        let mut start = Vec2::new(rect.left as f32, rect.top as f32) / density;
        let mut end = Vec2::new(rect.right as f32, rect.bottom as f32) / density;
        if (end - start).cmplt(viewport * 0.5).any() {
            start = Vec2::ZERO;
            end = viewport;
        }
        let mut trailing = (viewport - end).max(Vec2::ZERO);
        // Some full-screen Android windows include the navigation bar in the rect.
        if viewport.y > viewport.x {
            trailing.y = trailing.y.max(48.0);
        } else if trailing.x == 0.0 && start.x == 0.0 && trailing.y == 0.0 {
            trailing.x = 48.0;
        }
        let safe = viewport - start - trailing;
        let (_, zoom) = BoardLayout::fit(safe);
        let margin = UiRect {
            left: px(start.x / zoom),
            right: px(trailing.x / zoom),
            top: px(start.y / zoom),
            bottom: px(trailing.y / zoom),
        };
        if board.margin != margin {
            board.margin = margin;
        }
        safe
    };
    let (fitted, fitted_scale) = BoardLayout::fit(viewport);
    let size = fitted.size();
    layout.set_if_neq(fitted);
    if board.width != px(size.x) || board.height != px(size.y) {
        board.width = px(size.x);
        board.height = px(size.y);
    }
    if scale.0 != fitted_scale {
        scale.0 = fitted_scale;
    }
}

// Each region owns a stable, board-sized coordinate space. Replace only
// its children when its displayed content changes.
struct Region<K> {
    root: Entity,
    current: Option<K>,
}

impl<K: PartialEq> Region<K> {
    fn new(commands: &mut Commands, board: Entity) -> Self {
        let root = commands
            .spawn((
                ChildOf(board),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ))
            .id();
        Self {
            root,
            current: None,
        }
    }

    fn update(
        &mut self,
        commands: &mut Commands,
        key: K,
        render: impl FnOnce(&mut ChildSpawnerCommands),
    ) {
        if self.current.as_ref() == Some(&key) {
            return;
        }
        self.current = Some(key);
        commands
            .entity(self.root)
            .despawn_related::<Children>()
            .with_children(render);
    }
}

#[derive(PartialEq)]
struct ColumnView {
    cards: Vec<paciencia::game::TableauCard>,
    selected: Option<(usize, Accent)>,
    destination: Accent,
    hidden: usize,
}

struct BoardRegions {
    phase: deal::Phase,
    board: Entity,
    labels: Region<()>,
    toolbar: Region<usize>,
    stock: Region<(usize, bool, bool, Accent)>,
    waste: Region<(Vec<Card>, bool, Accent)>,
    foundations: [Region<(Option<Card>, Accent)>; 4],
    columns: [Region<ColumnView>; 7],
    footer: Region<&'static str>,
    overlay: Region<(BoardInteraction, bool, usize)>,
}

impl BoardRegions {
    fn new(commands: &mut Commands, board: Entity) -> Self {
        Self {
            board,
            phase: deal::Phase::Idle,
            labels: Region::new(commands, board),
            toolbar: Region::new(commands, board),
            stock: Region::new(commands, board),
            waste: Region::new(commands, board),
            foundations: std::array::from_fn(|_| Region::new(commands, board)),
            columns: std::array::from_fn(|_| Region::new(commands, board)),
            footer: Region::new(commands, board),
            overlay: Region::new(commands, board),
        }
    }
}

fn rebuild_board(
    mut commands: Commands,
    board: Single<Entity, With<Board>>,
    game: Res<Game>,
    fonts: Res<BoardFonts>,
    interaction: Res<BoardInteraction>,
    layout: Res<BoardLayout>,
    history: Res<History>,
    transition: Option<Res<deal::Transition>>,
    mut cache: Local<Option<BoardRegions>>,
) {
    let phase = transition.as_deref().map_or(deal::Phase::Idle, |t| t.phase);
    let reset = layout.is_changed()
        || cache
            .as_ref()
            .is_none_or(|regions| regions.board != *board || regions.phase != phase);
    if !game.is_changed() && !interaction.is_changed() && !reset && !history.is_changed() {
        return;
    }

    let source = interaction.active_source();
    let lifted = interaction.drag.map(|drag| drag.source);
    let source_accent = if lifted.is_some() {
        Accent::None
    } else {
        Accent::Selection
    };
    let flight = interaction.flight;
    if reset {
        commands.entity(*board).despawn_related::<Children>();
        *cache = Some(BoardRegions::new(&mut commands, *board));
    }
    let regions = cache.as_mut().unwrap();
    let padding = layout.padding();
    let span = layout.size().x - 2.0 * padding;
    let portrait = layout.is_portrait();
    let label_size = if portrait { 27.0 } else { 15.0 };
    let header_size = if portrait { 54.0 } else { 40.0 };
    let header_rule = if portrait { 183.0 } else { 86.0 };
    let piles_y = layout.piles_y();
    let labels_y = piles_y - label_size - 12.0;
    let stock_x = layout.column_x(0);
    let waste_x = layout.column_x(1);
    regions.labels.update(&mut commands, (), |ui| {
        text(
            ui,
            "Paciência",
            &fonts.heading,
            header_size,
            CREAM,
            padding,
            19.0,
        );
        ui.spawn((area(padding, header_rule, span, 1.0), BackgroundColor(RULE)));
        text(
            ui,
            "Descarte",
            &fonts.mono,
            label_size,
            MUTED,
            waste_x,
            labels_y,
        );
        text(
            ui,
            "Fundações",
            &fonts.mono,
            label_size,
            MUTED,
            layout.column_x(3),
            labels_y,
        );
        let tableau_y = layout.tableau_y();
        let section_rule = tableau_y - if portrait { 72.0 } else { 44.0 };
        ui.spawn((
            area(padding, section_rule, span, 1.0),
            BackgroundColor(RULE),
        ));
        text(
            ui,
            "Colunas",
            &fonts.mono,
            label_size,
            MUTED,
            padding,
            tableau_y - label_size - 12.0,
        );
    });
    regions
        .toolbar
        .update(&mut commands, history.moves(), |ui| {
            draw_toolbar(
                ui,
                *layout,
                &fonts.mono,
                history.moves(),
                phase == deal::Phase::Idle,
            )
        });
    if phase != deal::Phase::Idle {
        if reset {
            regions.phase = phase;
            commands.entity(regions.overlay.root).with_children(|ui| {
                text(
                    ui,
                    "Monte",
                    &fonts.mono,
                    label_size,
                    MUTED,
                    stock_x,
                    labels_y,
                );
                deal::draw(
                    ui,
                    history.gather.as_ref().unwrap_or(&game),
                    *layout,
                    &fonts.mono,
                    phase,
                );
            });
        }
        return;
    }
    let recycling = flight.is_some_and(|f| f.destination == Landing::Stock);
    let stock_accent = if interaction.stock_pressed {
        Accent::StockPressed
    } else if interaction.hint == Some(Action::Stock) {
        Accent::Destination
    } else {
        Accent::None
    };
    regions.stock.update(
        &mut commands,
        (
            game.stock.len(),
            game.waste.is_empty(),
            recycling,
            stock_accent,
        ),
        |ui| {
            let stock_label = if portrait {
                "Monte".to_owned()
            } else {
                format!("Monte · {}", game.stock.len())
            };
            text(
                ui,
                stock_label,
                &fonts.mono,
                label_size,
                MUTED,
                stock_x,
                labels_y,
            );
            if recycling {
                draw_slot(ui, stock_x, piles_y, None, &fonts.mono, Accent::None);
            } else if game.stock.is_empty() {
                let mark = (!game.waste.is_empty()).then_some(SlotMark::Recycle(if portrait {
                    24.0
                } else {
                    16.0
                }));
                draw_slot(ui, stock_x, piles_y, mark, &fonts.mono, stock_accent);
            } else {
                draw_accented_back(ui, stock_x, piles_y, &fonts.mono, stock_accent);
                if portrait {
                    let count = game.stock.len().to_string();
                    let x = stock_x + (CARD_WIDTH - count.len() as f32 * 26.0 * 0.6) / 2.0;
                    text(ui, count, &fonts.mono, 26.0, GOLD, x, piles_y + 103.0);
                }
            }
        },
    );
    let returning = flight.is_some_and(|f| f.destination == Landing::ReturnWaste);
    let removed = usize::from(lifted == Some(MoveSource::Waste) || returning);
    let waste = &game.waste[..game.waste.len() - removed];
    let waste = &waste[waste.len().saturating_sub(VISIBLE_WASTE_CARDS)..];
    let drawing = flight.is_some_and(|flight| flight.destination == Landing::Waste);
    let accent = if source == Some(MoveSource::Waste) {
        source_accent
    } else {
        Accent::None
    };
    regions
        .waste
        .update(&mut commands, (waste.to_vec(), drawing, accent), |ui| {
            let visible = waste.len().saturating_sub(usize::from(drawing));
            if visible == 0 {
                draw_slot(ui, waste_x, piles_y, None, &fonts.mono, Accent::None);
            }
            for (index, &card) in waste.iter().take(visible).enumerate() {
                let x = layout.waste_x(index);
                if index + 1 < waste.len() {
                    draw_waste_tab(ui, Vec2::new(x, piles_y), card, &fonts.mono);
                    continue;
                }
                draw_face(
                    ui,
                    Vec2::new(x, piles_y),
                    card,
                    &fonts.mono,
                    accent,
                    CARD_HEIGHT,
                    layout.rank_size(),
                );
            }
        });
    for (index, suit) in BoardLayout::FOUNDATIONS.into_iter().enumerate() {
        let pile = &game.foundations[suit as usize];
        let x = layout.column_x(index + 3);
        let accent = if source == Some(MoveSource::Foundation(suit)) {
            source_accent
        } else {
            destination_accent(&game, *interaction, MoveDestination::Foundation(suit))
        };
        let landing = flight.map_or(0, |flight| {
            flight.cards_landing_on(MoveDestination::Foundation(suit))
        });
        let removed = usize::from(lifted == Some(MoveSource::Foundation(suit)));
        let top = pile[..pile.len() - landing - removed].last().copied();
        regions.foundations[index].update(&mut commands, (top, accent), |ui| {
            if let Some(card) = top {
                draw_face(
                    ui,
                    Vec2::new(x, piles_y),
                    card,
                    &fonts.mono,
                    accent,
                    CARD_HEIGHT,
                    layout.rank_size(),
                );
            } else {
                draw_slot(
                    ui,
                    x,
                    piles_y,
                    Some(SlotMark::Suit(suit)),
                    &fonts.mono,
                    accent,
                );
            }
        });
    }
    for (index, pile) in game.tableau.iter().enumerate() {
        let target = MoveDestination::Tableau(index);
        let selected = match source {
            Some(MoveSource::Tableau { column, first_card }) if column == index => {
                Some((first_card, source_accent))
            }
            _ => None,
        };
        let destination = destination_accent(&game, *interaction, target);
        // Omit cards carried by the preview or the animation layer.
        let hidden = match lifted {
            Some(MoveSource::Tableau { column, first_card }) if column == index => {
                pile.len() - first_card
            }
            _ => flight.map_or(0, |f| {
                f.cards_landing_on(target) + usize::from(f.reveal == Some(index))
            }),
        };
        let region = &mut regions.columns[index];
        if region.current.as_ref().is_some_and(|old| {
            old.cards == *pile
                && old.selected == selected
                && old.destination == destination
                && old.hidden == hidden
        }) {
            continue;
        }
        let view = ColumnView {
            cards: pile.clone(),
            selected,
            destination,
            hidden,
        };
        region.update(&mut commands, view, |ui| {
            draw_column(
                ui,
                index,
                &game,
                &fonts.mono,
                *interaction,
                *layout,
                pile.len() - hidden,
            );
        });
    }
    if interaction.finishing || game.can_finish() {
        let (label, colors) = if interaction.finishing {
            (
                if flight.is_some() {
                    "Finalizando... 3×"
                } else {
                    if portrait {
                        "Calculando\njogadas..."
                    } else {
                        "Calculando jogadas..."
                    }
                },
                (BACKDROP, GOLD, GOLD),
            )
        } else {
            (
                if portrait {
                    "Finalizar\nautomaticamente"
                } else {
                    "Finalizar automaticamente"
                },
                (GOLD, GOLD, BLACK_INK),
            )
        };
        regions.footer.update(&mut commands, label, |ui| {
            draw_control_button(
                ui,
                layout.finish_button(),
                label,
                &fonts.mono,
                if portrait { 26.0 } else { 20.0 },
                colors,
            )
        });
    } else if !game.is_won() {
        let touch = cfg!(target_os = "android");
        let hint = if interaction.no_hint {
            "Sem dica disponível"
        } else if interaction.hint == Some(Action::Stock) {
            if game.stock.is_empty() {
                "Recicle o monte"
            } else {
                "Compre no monte"
            }
        } else if portrait {
            if interaction.drag.is_some() {
                "Solte no destino\ndestacado"
            } else if source.is_some() {
                if touch {
                    "Toque no destino\npara mover"
                } else {
                    "Clique no destino\npara mover"
                }
            } else if touch {
                "Toque ou arraste\npara mover"
            } else {
                "Clique ou arraste\npara mover"
            }
        } else if interaction.drag.is_some() {
            "Solte em um destino destacado"
        } else if source.is_some() {
            if touch {
                "Toque no destino para mover"
            } else {
                "Clique no destino para mover"
            }
        } else if touch {
            "Toque no monte para comprar · Toque ou arraste para mover"
        } else {
            "Clique no monte para comprar · Clique ou arraste para mover"
        };
        regions.footer.update(&mut commands, hint, |ui| {
            if portrait {
                let bounds = layout.finish_button();
                ui.spawn(area(
                    bounds.min.x,
                    bounds.min.y,
                    bounds.width(),
                    bounds.height(),
                ))
                .with_children(|center| centered_symbol(center, hint, &fonts.mono, 24., MUTED));
                return;
            }
            text(ui, hint, &fonts.mono, 14.0, MUTED, padding, layout.hint_y())
        });
    } else {
        regions.footer.update(&mut commands, "", |_| {});
    }
    regions.overlay.update(
        &mut commands,
        (*interaction, game.is_won(), history.moves()),
        |ui| {
            if let Some(drag) = interaction.drag {
                draw_drag_preview(ui, &game, drag.source, &fonts.mono, *layout);
            }
            if let Some(prompt) = interaction.prompt {
                draw_restart_confirmation(ui, *layout, &fonts, prompt);
            } else if let Some(flight) = flight {
                draw_flight(ui, &game, flight, &fonts.mono, *layout);
            } else if game.is_won() {
                draw_victory(ui, *layout, &fonts, history.moves());
            }
        },
    );
}

fn draw_toolbar(
    ui: &mut ChildSpawnerCommands,
    layout: BoardLayout,
    font: &Handle<Font>,
    moves: usize,
    ready: bool,
) {
    let portrait = layout.is_portrait();
    text(
        ui,
        format!("Jogadas · {moves}"),
        font,
        if portrait { 29.0 } else { 16.0 },
        MUTED,
        if portrait { layout.padding() } else { 350.0 },
        if portrait { 111.0 } else { 38.0 },
    );
    if ready && portrait {
        let bar = layout.floating_bar();
        let radius = BorderRadius::all(px(38.));
        ui.spawn((
            Node {
                border_radius: radius,
                ..area(bar.min.x, bar.min.y + 7., bar.width(), bar.height())
            },
            BackgroundColor(Color::srgba(0., 0., 0., 0.26)),
        ));
        ui.spawn((
            Node {
                border: UiRect::all(px(2.)),
                border_radius: radius,
                ..area(bar.min.x, bar.min.y, bar.width(), bar.height())
            },
            BorderColor::all(RULE),
            BackgroundColor(BACKDROP),
        ));
    }
    draw_controls(ui, layout, font, moves, false, ready);
}

fn draw_victory(
    ui: &mut ChildSpawnerCommands,
    layout: BoardLayout,
    fonts: &BoardFonts,
    moves: usize,
) {
    draw_modal(ui, layout, |overlay, panel| {
        text(
            overlay,
            "Você venceu!",
            &fonts.heading,
            53.0,
            CREAM,
            panel.min.x + 38.0,
            panel.min.y + 35.0,
        );
        text(
            overlay,
            format!("52 cartas nas fundações · {moves} jogadas"),
            &fonts.mono,
            24.0,
            MUTED,
            panel.min.x + 38.0,
            panel.min.y + 127.0,
        );
        draw_controls(overlay, layout, &fonts.mono, moves, true, true);
    });
}

fn draw_restart_confirmation(
    ui: &mut ChildSpawnerCommands,
    layout: BoardLayout,
    fonts: &BoardFonts,
    prompt: input::Prompt,
) {
    draw_modal(ui, layout, |overlay, panel| {
        let x = panel.min.x + 38.0;
        text(
            overlay,
            if prompt == input::Prompt::Stuck {
                "Partida travada"
            } else {
                "Começar nova partida?"
            },
            &fonts.heading,
            49.0,
            CREAM,
            x,
            panel.min.y + 35.0,
        );
        text(
            overlay,
            if prompt == input::Prompt::Stuck {
                "Não há como avançar nesta posição.\nVocê pode continuar e usar Desfazer."
            } else {
                "O progresso da partida atual\nserá perdido."
            },
            &fonts.mono,
            27.0,
            MUTED,
            x,
            panel.min.y + 122.0,
        );
        for choice in RestartChoice::ALL {
            let (label, colors) = match choice {
                RestartChoice::Cancel => (
                    if prompt == input::Prompt::Stuck {
                        "Continuar"
                    } else {
                        "Cancelar"
                    },
                    (BACKDROP, RULE, CREAM),
                ),
                RestartChoice::Confirm => ("Iniciar nova partida", (GOLD, GOLD, BLACK_INK)),
            };
            draw_control_button(
                overlay,
                layout.restart_choice(choice),
                label,
                &fonts.mono,
                26.0,
                colors,
            );
        }
    });
}

fn draw_modal(
    ui: &mut ChildSpawnerCommands,
    layout: BoardLayout,
    content: impl FnOnce(&mut ChildSpawnerCommands, Rect),
) {
    let board_size = layout.size() - Vec2::splat(2.0);
    let panel = layout.victory_panel();
    ui.spawn((
        GlobalZIndex(2),
        Node {
            border_radius: BorderRadius::all(px(20)),
            ..area(0.0, 0.0, board_size.x, board_size.y)
        },
        BackgroundColor(Color::srgba(0.015, 0.052, 0.047, 0.86)),
    ))
    .with_children(|overlay| {
        overlay.spawn((
            Node {
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(24)),
                ..area(panel.min.x, panel.min.y, panel.width(), panel.height())
            },
            BorderColor::all(GOLD),
            BackgroundColor(FELT),
        ));
        content(overlay, panel);
    });
}

fn draw_controls(
    ui: &mut ChildSpawnerCommands,
    layout: BoardLayout,
    font: &Handle<Font>,
    moves: usize,
    won: bool,
    ready: bool,
) {
    let size = if layout.is_portrait() || won {
        28.0
    } else {
        16.0
    };
    for control in layout.controls(won) {
        if layout.is_portrait() && !ready && control != Control::Undo {
            continue;
        }
        let bounds = layout.control(control, won);
        let (label, fill, border, ink) = match control {
            Control::Hint => ("Dica", BACKDROP, RULE, CREAM),
            Control::Undo if moves == 0 => ("Desfazer", BACKDROP, RULE, RULE),
            Control::Undo => ("Desfazer", BACKDROP, RULE, CREAM),
            Control::NewGame => (
                if won {
                    "Jogar novamente"
                } else {
                    "Nova Partida"
                },
                GOLD,
                GOLD,
                BLACK_INK,
            ),
        };
        draw_control_button(ui, bounds, label, font, size, (fill, border, ink));
    }
}

#[derive(Component)]
struct ButtonStyle {
    bounds: Rect,
    fill: Color,
    ink: Color,
}

fn update_button_colors(
    pointer: Res<input::Pointer>,
    mut buttons: Query<(Entity, &ButtonStyle, &mut BackgroundColor)>,
    children: Query<&Children>,
    mut labels: Query<&mut TextColor>,
) {
    for (button, style, mut background) in &mut buttons {
        let pressed = pointer.pressed_button == Some(style.bounds);
        let (fill, ink) = if pressed {
            (style.ink, style.fill)
        } else {
            (style.fill, style.ink)
        };
        if background.0 == fill {
            continue;
        }
        background.0 = fill;
        for entity in children.iter_descendants(button) {
            if let Ok(mut label) = labels.get_mut(entity) {
                label.0 = ink;
            }
        }
    }
}

fn draw_control_button(
    ui: &mut ChildSpawnerCommands,
    bounds: Rect,
    label: &str,
    font: &Handle<Font>,
    size: f32,
    (fill, border, ink): (Color, Color, Color),
) {
    ui.spawn((
        Node {
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(if bounds.height() >= 90. { 22. } else { 10. })),
            ..area(bounds.min.x, bounds.min.y, bounds.width(), bounds.height())
        },
        ButtonStyle { bounds, fill, ink },
        BorderColor::all(border),
        BackgroundColor(fill),
    ))
    .with_children(|button| centered_symbol(button, label, font, size, ink));
}

#[derive(Clone, Copy, PartialEq)]
enum Accent {
    None,
    Selection,
    StockPressed,
    Destination,
}

impl Accent {
    fn border(self, ordinary: Color) -> (f32, Color) {
        match self {
            Self::None => (1.0, ordinary),
            Self::Selection | Self::StockPressed => (6.0, Color::srgb(0.06, 0.40, 1.0)),
            Self::Destination => (5.0, Color::srgb(0.96, 0.30, 0.32)),
        }
    }

    fn shadow(self) -> BoxShadow {
        match self {
            Self::Destination | Self::StockPressed => BoxShadow::new(
                if self == Self::StockPressed {
                    Color::srgba(0.06, 0.40, 1.0, 0.72)
                } else {
                    Color::srgba(0.98, 0.17, 0.24, 0.66)
                },
                px(0.0),
                px(0.0),
                px(3.0),
                px(11.0),
            ),
            _ => BoxShadow::default(),
        }
    }
}

fn destination_accent(
    game: &Game,
    interaction: BoardInteraction,
    destination: MoveDestination,
) -> Accent {
    if let Some(Action::Move(_, target)) = interaction.hint
        && target != destination
    {
        return Accent::None;
    }
    if interaction
        .active_source()
        .is_some_and(|source| game.can_move(source, destination))
    {
        Accent::Destination
    } else {
        Accent::None
    }
}

fn draw_column(
    ui: &mut ChildSpawnerCommands,
    index: usize,
    game: &Game,
    font: &Handle<Font>,
    interaction: BoardInteraction,
    layout: BoardLayout,
    visible: usize,
) {
    let pile = &game.tableau[index];
    let x = layout.column_x(index);
    let target = MoveDestination::Tableau(index);
    let source = interaction.active_source();
    let destination = destination_accent(game, interaction, target);
    if visible == 0 {
        draw_slot(ui, x, layout.tableau_y(), None, font, destination);
        return;
    }

    for (card_index, (entry, (y, visible_height))) in pile
        .iter()
        .zip(layout.column(pile))
        .take(visible)
        .enumerate()
    {
        if entry.face_up {
            let accent = if matches!(source, Some(MoveSource::Tableau { column, first_card }) if column == index && first_card <= card_index)
            {
                Accent::Selection
            } else if card_index + 1 == pile.len() {
                destination
            } else {
                Accent::None
            };
            draw_face(
                ui,
                Vec2::new(x, y),
                entry.card,
                font,
                accent,
                visible_height,
                layout.rank_size(),
            );
        } else {
            draw_back(ui, x, y, font);
        }
    }
}

fn draw_waste_tab(ui: &mut ChildSpawnerCommands, position: Vec2, card: Card, font: &Handle<Font>) {
    ui.spawn((
        Node {
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(7)),
            ..area(position.x, position.y, CARD_WIDTH, CARD_HEIGHT)
        },
        BorderColor::all(Color::srgb(0.71, 0.69, 0.56)),
        BackgroundColor(CREAM),
    ))
    .with_children(|tab| {
        text(
            tab,
            format!("{}\n{}", rank_label(card.rank), suit_glyph(card.suit)),
            font,
            24.0,
            suit_ink(card.suit),
            5.0,
            5.0,
        );
    });
}

enum SlotMark {
    Suit(Suit),
    Recycle(f32),
}

fn draw_slot(
    ui: &mut ChildSpawnerCommands,
    x: f32,
    y: f32,
    mark: Option<SlotMark>,
    font: &Handle<Font>,
    accent: Accent,
) {
    let (width, border) = accent.border(RULE);
    ui.spawn((
        card_area(x, y, width),
        BorderColor::all(border),
        BackgroundColor(Color::srgb(0.034, 0.164, 0.129)),
        accent.shadow(),
    ))
    .with_children(|slot| match mark {
        Some(SlotMark::Suit(suit)) => {
            let color = match suit {
                Suit::Diamonds | Suit::Hearts => Color::srgb(0.79, 0.54, 0.48),
                Suit::Clubs | Suit::Spades => Color::srgb(0.49, 0.68, 0.59),
            };
            centered_symbol(slot, suit_glyph(suit), font, 45.0, color);
        }
        Some(SlotMark::Recycle(size)) => centered_symbol(slot, "Reciclar", font, size, GOLD),
        None => {}
    });
}

fn draw_back(ui: &mut ChildSpawnerCommands, x: f32, y: f32, font: &Handle<Font>) {
    draw_accented_back(ui, x, y, font, Accent::None);
}

fn draw_accented_back(
    ui: &mut ChildSpawnerCommands,
    x: f32,
    y: f32,
    font: &Handle<Font>,
    accent: Accent,
) {
    let (width, border) = accent.border(GOLD);
    ui.spawn((
        card_area(x, y, width),
        BorderColor::all(border),
        accent.shadow(),
        BackgroundColor(Color::srgb(0.035, 0.16, 0.15)),
    ))
    .with_children(|back| {
        back.spawn((
            Node {
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(6)),
                ..area(
                    6.0 - width,
                    6.0 - width,
                    CARD_WIDTH - 12.0,
                    CARD_HEIGHT - 12.0,
                )
            },
            BorderColor::all(Color::srgb(0.40, 0.51, 0.34)),
            BackgroundColor(Color::srgb(0.06, 0.26, 0.225)),
        ));
        centered_symbol(back, "♦", font, 42.0, GOLD);
    });
}

fn draw_face(
    ui: &mut ChildSpawnerCommands,
    position: Vec2,
    card: Card,
    font: &Handle<Font>,
    accent: Accent,
    visible_height: f32,
    rank_size: f32,
) {
    let ink = suit_ink(card.suit);
    let suit = suit_glyph(card.suit);
    let (width, border) = accent.border(Color::srgb(0.71, 0.69, 0.56));
    let label_size = (visible_height - width - 1.0).clamp(8.0, rank_size);
    let label_top = if visible_height >= 32.0 { 6.0 } else { 0.0 };
    let fill = CREAM;
    ui.spawn((
        card_area(position.x, position.y, width),
        BorderColor::all(border),
        BackgroundColor(fill),
        accent.shadow(),
    ))
    .with_children(|face| {
        text(
            face,
            format!("{}{suit}", rank_label(card.rank)),
            font,
            label_size,
            ink,
            9.0,
            label_top,
        );
        centered_symbol(face, suit, font, 59.0, ink);
    });
}

fn suit_ink(suit: Suit) -> Color {
    match suit {
        Suit::Diamonds | Suit::Hearts => RED_INK,
        Suit::Clubs | Suit::Spades => BLACK_INK,
    }
}

#[derive(Component)]
struct FlyingCard {
    flip: bool,
    from: Vec2,
    to: Vec2,
}

#[derive(Component)]
struct FlipSide {
    front: bool,
}

fn draw_flight(
    ui: &mut ChildSpawnerCommands,
    game: &Game,
    flight: Flight,
    font: &Handle<Font>,
    layout: BoardLayout,
) {
    ui.spawn((
        GlobalZIndex(1),
        area(0.0, 0.0, layout.size().x, layout.size().y),
    ))
    .with_children(|overlay| {
        let mut spawn_card = |from: Vec2, card, to, visible_height, flip: bool| {
            overlay
                .spawn((
                    FlyingCard { from, to, flip },
                    UiTransform::from_xy(px(from.x), px(from.y)),
                    area(0.0, 0.0, CARD_WIDTH, CARD_HEIGHT),
                ))
                .with_children(|wrapper| {
                    let face = |children: &mut ChildSpawnerCommands| {
                        draw_face(
                            children,
                            Vec2::ZERO,
                            card,
                            font,
                            Accent::None,
                            visible_height,
                            layout.rank_size(),
                        );
                    };
                    if flip {
                        wrapper
                            .spawn((
                                FlipSide { front: false },
                                area(0.0, 0.0, CARD_WIDTH, CARD_HEIGHT),
                            ))
                            .with_children(|back| draw_back(back, 0.0, 0.0, font));
                        wrapper
                            .spawn((
                                FlipSide { front: true },
                                Visibility::Hidden,
                                area(0.0, 0.0, CARD_WIDTH, CARD_HEIGHT),
                            ))
                            .with_children(face);
                    } else {
                        face(wrapper);
                    }
                });
        };

        // Draw the newly exposed card underneath the moving run.
        if let Some(column) = flight.reveal {
            let pile = &game.tableau[column];
            let (y, height) = layout.column(pile).last().unwrap();
            let at = Vec2::new(layout.column_x(column), y);
            spawn_card(at, pile.last().unwrap().card, at, height, true);
        }
        match flight.destination {
            Landing::Stock => {
                let card = game.stock[0];
                spawn_card(
                    flight.origin,
                    card,
                    Vec2::new(layout.column_x(0), layout.piles_y()),
                    CARD_HEIGHT,
                    true,
                );
            }
            Landing::Waste | Landing::ReturnWaste => {
                let card = *game.waste.last().expect("drawn card is in the discard");
                let to = Vec2::new(layout.waste_top_x(game.waste.len()), layout.piles_y());
                spawn_card(
                    flight.origin,
                    card,
                    to,
                    CARD_HEIGHT,
                    flight.destination == Landing::Waste,
                );
            }
            Landing::Pile(MoveDestination::Tableau(column)) => {
                let pile = &game.tableau[column];
                for (index, (entry, (y, height))) in pile
                    .iter()
                    .zip(layout.column(pile))
                    .skip(pile.len() - flight.count)
                    .enumerate()
                {
                    spawn_card(
                        flight.origin + Vec2::Y * (index as f32 * flight.step),
                        entry.card,
                        Vec2::new(layout.column_x(column), y),
                        height,
                        false,
                    );
                }
            }
            Landing::Pile(MoveDestination::Foundation(suit)) => {
                let card = *game.foundations[suit as usize]
                    .last()
                    .expect("card has landed in the model");
                let to = Vec2::new(layout.foundation_x(suit), layout.piles_y());
                spawn_card(flight.origin, card, to, CARD_HEIGHT, false);
            }
        }
    });
}

fn animate_cards(
    interaction: Res<BoardInteraction>,
    mut cards: Query<(&FlyingCard, &mut UiTransform)>,
    mut sides: Query<(&FlipSide, &mut Visibility)>,
) {
    if let Some(flight) = interaction.flight {
        let t = flight.progress();
        let eased = t * t * (3.0 - 2.0 * t);
        for (card, mut transform) in &mut cards {
            let position = card.from.lerp(card.to, eased);
            transform.translation = Val2::px(position.x, position.y);
            if card.flip {
                transform.scale.x = (std::f32::consts::PI * t).cos().abs().max(0.02);
            }
        }
        if flight.reveal.is_some() || matches!(flight.destination, Landing::Waste | Landing::Stock)
        {
            for (side, mut visibility) in &mut sides {
                let visible =
                    if side.front == ((t >= 0.5) != (flight.destination == Landing::Stock)) {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                visibility.set_if_neq(visible);
            }
        }
    }
}

fn draw_drag_preview(
    ui: &mut ChildSpawnerCommands,
    game: &Game,
    source: MoveSource,
    font: &Handle<Font>,
    layout: BoardLayout,
) {
    ui.spawn((
        DragPreview,
        GlobalZIndex(1),
        area(0.0, 0.0, CARD_WIDTH, CARD_HEIGHT),
    ))
    .with_children(|preview| {
        let single_card = match source {
            MoveSource::Waste => game.waste.last(),
            MoveSource::Foundation(suit) => game.foundations[suit as usize].last(),
            MoveSource::Tableau { column, first_card } => {
                let step = layout.revealed_step();
                for (index, entry) in game.tableau[column][first_card..].iter().enumerate() {
                    draw_face(
                        preview,
                        Vec2::new(0.0, index as f32 * step),
                        entry.card,
                        font,
                        Accent::Selection,
                        step,
                        layout.rank_size(),
                    );
                }
                None
            }
        };
        if let Some(&card) = single_card {
            draw_face(
                preview,
                Vec2::ZERO,
                card,
                font,
                Accent::Selection,
                CARD_HEIGHT,
                layout.rank_size(),
            );
        }
    });
}

fn card_area(x: f32, y: f32, border_width: f32) -> Node {
    Node {
        border: UiRect::all(px(border_width)),
        border_radius: BorderRadius::all(px(10)),
        ..area(x, y, CARD_WIDTH, CARD_HEIGHT)
    }
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(width),
        height: px(height),
        ..default()
    }
}

fn centered_symbol(
    ui: &mut ChildSpawnerCommands,
    glyph: &str,
    font: &Handle<Font>,
    size: f32,
    ink: Color,
) {
    ui.spawn(Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        ..default()
    })
    .with_children(|center| {
        center.spawn((
            Text::new(glyph),
            TextLayout::justify(Justify::Center),
            TextFont {
                font: font.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(ink),
        ));
    });
}

fn text(
    ui: &mut ChildSpawnerCommands,
    value: impl Into<String>,
    font: &Handle<Font>,
    size: f32,
    color: Color,
    x: f32,
    y: f32,
) {
    ui.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(x),
            top: px(y),
            ..default()
        },
        Text::new(value),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    ));
}

fn suit_glyph(suit: Suit) -> &'static str {
    match suit {
        Suit::Clubs => "♣",
        Suit::Diamonds => "♦",
        Suit::Hearts => "♥",
        Suit::Spades => "♠",
    }
}

fn rank_label(rank: Rank) -> String {
    match rank {
        Rank::Ace => "A".into(),
        Rank::Jack => "J".into(),
        Rank::Queen => "Q".into(),
        Rank::King => "K".into(),
        rank => (rank as u8).to_string(),
    }
}
