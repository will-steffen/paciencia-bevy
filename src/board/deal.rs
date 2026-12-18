use super::*;

const GATHER_SPREAD: f32 = 0.48;
const STEP: f32 = 0.038;
const FLIGHT: f32 = 0.32;
const STOCK_START: f32 = 0.12 + 28.0 * STEP + 0.12;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Gather,
    #[default]
    Deal,
    Idle,
}

#[derive(Default, Resource)]
pub(super) struct Transition {
    pub(super) phase: Phase,
    elapsed: f32,
}

pub(super) fn advance(
    time: Res<Time>,
    mut history: ResMut<History>,
    mut state: ResMut<Transition>,
) {
    if history.gather.is_some() && state.phase != Phase::Gather {
        state.phase = Phase::Gather;
        state.elapsed = 0.0;
        return;
    }
    if state.phase == Phase::Idle {
        return;
    }
    // Don't skip the deal when the first frame or a resume takes a long time.
    state.elapsed += time.delta_secs().min(0.05);
    match state.phase {
        Phase::Gather if state.elapsed >= GATHER_SPREAD + FLIGHT => {
            history.gather = None;
            *state = Transition::default();
        }
        Phase::Deal if state.elapsed >= STOCK_START + FLIGHT => state.phase = Phase::Idle,
        _ => {}
    }
}

#[derive(Component)]
pub(super) struct Motion {
    deck: Vec2,
    table: Vec2,
    start: f32,
    flip: bool,
}

#[derive(Component)]
pub(super) struct Front(bool);

struct Piece {
    table: Vec2,
    face: Option<Card>,
    height: f32,
    row: usize,
}

fn pieces(game: &Game, layout: BoardLayout, phase: Phase) -> Vec<Piece> {
    let mut cards = Vec::with_capacity(32);
    let mut pile = |x, face| {
        cards.push(Piece {
            table: Vec2::new(x, layout.piles_y()),
            face,
            height: CARD_HEIGHT,
            row: 0,
        })
    };
    // Only the exposed cards of the packets are visible on the board.
    if !game.stock.is_empty() {
        pile(layout.column_x(0), None);
    }
    let waste = &game.waste[game.waste.len().saturating_sub(VISIBLE_WASTE_CARDS)..];
    for (i, &card) in waste.iter().enumerate() {
        pile(layout.waste_x(i), Some(card));
    }
    for suit in BoardLayout::FOUNDATIONS {
        let foundation = &game.foundations[suit as usize];
        if let Some(&card) = foundation.last() {
            pile(layout.foundation_x(suit), Some(card));
        }
    }
    for (column, stack) in game.tableau.iter().enumerate() {
        for (row, (entry, (y, height))) in stack.iter().zip(layout.column(stack)).enumerate() {
            cards.push(Piece {
                table: Vec2::new(layout.column_x(column), y),
                face: entry.face_up.then_some(entry.card),
                height,
                row,
            });
        }
    }
    if phase == Phase::Deal {
        // Keep the stock underneath and deal each row from left to right.
        cards[1..].sort_by_key(|card| card.row);
    }
    cards
}

pub(super) fn draw(
    ui: &mut ChildSpawnerCommands,
    game: &Game,
    layout: BoardLayout,
    font: &Handle<Font>,
    phase: Phase,
) {
    let deck = Vec2::new(
        (layout.size().x - CARD_WIDTH) / 2.0,
        layout.size().y - CARD_HEIGHT - 16.0,
    );
    let cards = pieces(game, layout, phase);
    let last = cards.len().saturating_sub(1);
    for (i, card) in cards.into_iter().enumerate() {
        let start = if phase == Phase::Gather {
            GATHER_SPREAD * (last - i) as f32 / last.max(1) as f32
        } else if i == 0 {
            STOCK_START
        } else {
            0.12 + (i - 1) as f32 * STEP
        };
        ui.spawn((
            area(0., 0., CARD_WIDTH, CARD_HEIGHT),
            Motion {
                deck,
                table: card.table,
                start,
                flip: card.face.is_some(),
            },
            ZIndex(0),
        ))
        .with_children(|wrapper| {
            wrapper
                .spawn((area(0., 0., CARD_WIDTH, CARD_HEIGHT), Front(false)))
                .with_children(|side| draw_back(side, 0., 0., font));
            if let Some(face) = card.face {
                wrapper
                    .spawn((area(0., 0., CARD_WIDTH, CARD_HEIGHT), Front(true)))
                    .with_children(|side| {
                        draw_face(
                            side,
                            Vec2::ZERO,
                            face,
                            font,
                            Accent::None,
                            card.height,
                            layout.rank_size(),
                        )
                    });
            }
        });
    }
}

pub(super) fn animate(
    state: Res<Transition>,
    mut cards: Query<(&Motion, &Children, &mut UiTransform, &mut ZIndex)>,
    mut sides: Query<(&Front, &mut Visibility)>,
) {
    if state.phase == Phase::Idle {
        return;
    }
    for (motion, children, mut transform, mut z) in &mut cards {
        let t = ((state.elapsed - motion.start) / FLIGHT).clamp(0., 1.);
        let travel = if state.phase == Phase::Gather {
            1. - t
        } else {
            t
        };
        let eased = travel * travel * (3. - 2. * travel);
        let arc = 4. * eased * (1. - eased);
        let position = motion.deck.lerp(motion.table, eased) - Vec2::Y * (36. * arc);
        let flip = if motion.flip {
            ((travel - 0.35) / 0.55).clamp(0., 1.)
        } else {
            0.
        };
        let width = (flip * std::f32::consts::PI).cos();
        transform.set_if_neq(UiTransform {
            translation: Val2::px(position.x, position.y),
            rotation: Rot2::radians(arc * (motion.table.x - motion.deck.x) * 0.00045),
            scale: Vec2::new(width.abs().max(0.025), 1.),
        });
        z.set_if_neq(ZIndex(i32::from(t > 0. && t < 1.)));
        for child in children.iter() {
            if let Ok((front, mut visibility)) = sides.get_mut(child) {
                visibility.set_if_neq(if front.0 == (width < 0.) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::SmallRng};
    use std::time::Duration;

    #[test]
    fn opening_deals_each_row_and_reveals_only_the_seven_tops() {
        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let layout = BoardLayout::fit(Vec2::new(390., 844.)).0;
        let pieces = pieces(&game, layout, Phase::Deal);
        assert_eq!(pieces.len(), 29);
        let mut iter = pieces.iter().skip(1);
        for row in 0..7 {
            for col in row..7 {
                let piece = iter.next().unwrap();
                assert_eq!(piece.table.x, layout.column_x(col));
                assert_eq!(piece.row, row);
                assert_eq!(
                    piece.face,
                    (row == col).then_some(game.tableau[col][row].card)
                );
            }
        }
    }

    #[test]
    fn restart_gathers_old_cards_then_deals_without_changing_the_new_game() {
        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Font>>()
            .init_resource::<BoardInteraction>()
            .init_resource::<History>()
            .init_resource::<Transition>()
            .insert_resource(game.clone())
            .insert_resource(BoardLayout::fit(Vec2::new(390., 844.)).0)
            .add_systems(Startup, setup_board)
            .add_systems(Update, (advance, rebuild_board, animate).chain());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
        let mut motions = app.world_mut().query::<(Entity, &Motion, &UiTransform)>();
        let ids: Vec<_> = motions
            .iter(app.world())
            .map(|(id, m, t)| {
                assert_eq!(t.translation, Val2::px(m.deck.x, m.deck.y));
                id
            })
            .collect();
        assert_eq!(ids.len(), 29);
        for _ in 0..10 {
            app.update();
        }
        assert!(
            ids.iter()
                .all(|&id| app.world().get::<Motion>(id).is_some())
        );
        for _ in 0..23 {
            app.update();
        }
        assert_eq!(app.world().resource::<Transition>().phase, Phase::Idle);
        assert_eq!(motions.iter(app.world()).count(), 0);
        let mut old = game.clone();
        old.waste.push(old.stock.pop().unwrap());
        app.world_mut().resource_mut::<History>().gather = Some(old);
        app.update();
        assert_eq!(app.world().resource::<Transition>().phase, Phase::Gather);
        assert_eq!(motions.iter(app.world()).count(), 30);
        for _ in 0..17 {
            app.update();
        }
        assert_eq!(app.world().resource::<Transition>().phase, Phase::Deal);
        assert_eq!(motions.iter(app.world()).count(), 29);
        for _ in 0..33 {
            app.update();
        }
        assert_eq!(app.world().resource::<Transition>().phase, Phase::Idle);
        assert_eq!(motions.iter(app.world()).count(), 0);
        assert_eq!(*app.world().resource::<Game>(), game);
        assert_eq!(app.world().resource::<History>().moves(), 0);
    }
}
