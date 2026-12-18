use bevy::prelude::*;
use paciencia::game::{Suit, TableauCard};

pub(super) const CARD_WIDTH: f32 = 112.0;
pub(super) const CARD_HEIGHT: f32 = 146.0;
pub(super) const VISIBLE_WASTE_CARDS: usize = 3;
const COLUMNS: f32 = 7.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Undo,
    NewGame,
    Hint,
}

impl Control {
    const BASIC: [Self; 2] = [Self::Undo, Self::NewGame];
    const ALL: [Self; 3] = [Self::Undo, Self::NewGame, Self::Hint];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RestartChoice {
    Cancel,
    Confirm,
}

impl RestartChoice {
    pub(super) const ALL: [Self; 2] = [Self::Cancel, Self::Confirm];
}

#[derive(Clone, Copy, PartialEq, Resource)]
pub(super) struct BoardLayout {
    portrait: bool,
    height: f32,
}

impl Default for BoardLayout {
    fn default() -> Self {
        Self {
            portrait: false,
            height: 694.0,
        }
    }
}

impl BoardLayout {
    pub(super) fn fit(viewport: Vec2) -> (Self, f32) {
        let portrait = viewport.y > viewport.x;
        let mut layout = if portrait {
            Self {
                portrait,
                height: 980.0,
            }
        } else {
            Self::default()
        };
        let margin = if portrait { 12.0 } else { 24.0 };
        let room = (viewport - Vec2::splat(margin)).max(Vec2::ONE);
        let scale = (room.x / layout.size().x)
            .min(room.y / layout.height)
            .min(1.35);
        if portrait {
            layout.height = room.y / scale;
        }
        (layout, scale)
    }

    pub(super) fn is_portrait(self) -> bool {
        self.portrait
    }

    pub(super) fn size(self) -> Vec2 {
        Vec2::new(
            2.0 * self.padding() + COLUMNS * CARD_WIDTH + (COLUMNS - 1.0) * self.gap(),
            self.height,
        )
    }

    pub(super) fn padding(self) -> f32 {
        if self.portrait { 12.0 } else { 32.0 }
    }

    fn gap(self) -> f32 {
        if self.portrait { 6.0 } else { 16.0 }
    }

    pub(super) fn column_x(self, index: usize) -> f32 {
        self.padding() + index as f32 * (CARD_WIDTH + self.gap())
    }

    // Visual order is independent of the solver and the storage indices.
    pub(super) const FOUNDATIONS: [Suit; 4] =
        [Suit::Spades, Suit::Hearts, Suit::Clubs, Suit::Diamonds];

    pub(super) fn foundation_x(self, suit: Suit) -> f32 {
        let index = Self::FOUNDATIONS.iter().position(|&s| s == suit).unwrap();
        self.column_x(3 + index)
    }

    pub(super) fn waste_x(self, index: usize) -> f32 {
        self.column_x(1) + index as f32 * 37.0
    }

    pub(super) fn waste_top_x(self, count: usize) -> f32 {
        self.waste_x(count.min(VISIBLE_WASTE_CARDS).saturating_sub(1))
    }

    pub(super) fn piles_y(self) -> f32 {
        if self.portrait { 254.0 } else { 133.0 }
    }

    pub(super) fn tableau_y(self) -> f32 {
        if self.portrait {
            (self.height * 0.30).clamp(500.0, 620.0)
        } else {
            347.0
        }
    }

    pub(super) fn hint_y(self) -> f32 {
        self.height - if self.portrait { 61.0 } else { 34.0 }
    }

    pub(super) fn floating_bar(self) -> Rect {
        Rect::from_corners(
            Vec2::new(24., self.height - 146.),
            Vec2::new(self.size().x - 24., self.height - 24.),
        )
    }

    pub(super) fn finish_button(self) -> Rect {
        if self.portrait {
            let bar = self.floating_bar();
            return Rect::from_corners(
                bar.min + Vec2::new(280., 16.),
                bar.max - Vec2::new(164., 16.),
            );
        }
        Rect::from_center_size(
            Vec2::new(self.size().x / 2., self.height - 31.),
            Vec2::new(380., 42.),
        )
    }

    pub(super) fn victory_panel(self) -> Rect {
        let half = Vec2::new(337.0, 170.0);
        let center = self.size() / 2.0;
        Rect::from_corners(center - half, center + half)
    }

    pub(super) fn restart_choice(self, choice: RestartChoice) -> Rect {
        let panel = self.victory_panel();
        let right = panel.max.x - 38.0;
        let bottom = panel.max.y - 34.0;
        let (left, right) = match choice {
            RestartChoice::Cancel => (panel.min.x + 38.0, right - 398.0),
            RestartChoice::Confirm => (right - 380.0, right),
        };
        Rect::from_corners(Vec2::new(left, bottom - 72.0), Vec2::new(right, bottom))
    }

    pub(super) fn controls(self, won: bool) -> impl Iterator<Item = Control> {
        let buttons: &[Control] = if won { &Control::BASIC } else { &Control::ALL };
        buttons.iter().copied()
    }

    pub(super) fn control(self, control: Control, won: bool) -> Rect {
        if self.portrait && !won {
            let bar = self.floating_bar();
            let middle = self.finish_button();
            let right = self.size().x - self.padding();
            return match control {
                Control::Undo => {
                    Rect::from_corners(Vec2::new(right - 216., 91.), Vec2::new(right, 165.))
                }
                Control::NewGame => Rect::from_corners(
                    bar.min + Vec2::splat(16.),
                    Vec2::new(middle.min.x - 16., middle.max.y),
                ),
                Control::Hint => Rect::from_corners(
                    Vec2::new(middle.max.x + 16., middle.min.y),
                    bar.max - Vec2::splat(16.),
                ),
            };
        }
        let (right, top, height, undo_width, new_width, gap) = if won {
            let panel = self.victory_panel();
            (
                panel.max.x - 38.0,
                panel.max.y - 106.0,
                72.0,
                230.0,
                350.0,
                18.0,
            )
        } else {
            (
                self.size().x - self.padding(),
                25.0,
                43.0,
                112.0,
                130.0,
                12.0,
            )
        };
        let (right, width) = match control {
            Control::Hint => (right - new_width - undo_width - 2. * gap, 84.),
            Control::Undo => (right - new_width - gap, undo_width),
            Control::NewGame => (right, new_width),
        };
        Rect::from_corners(
            Vec2::new(right - width, top),
            Vec2::new(right, top + height),
        )
    }

    pub(super) fn rank_size(self) -> f32 {
        if self.portrait { 31.0 } else { 22.0 }
    }

    pub(super) fn revealed_step(self) -> f32 {
        if self.portrait { 55.0 } else { 33.0 }
    }

    pub(super) fn column(self, pile: &[TableauCard]) -> impl Iterator<Item = (f32, f32)> + '_ {
        let gaps = pile.len().saturating_sub(1);
        let covered = pile
            .iter()
            .take(gaps)
            .filter(|entry| !entry.face_up)
            .count();
        let revealed = (gaps - covered) as f32;
        let covered = covered as f32;
        let footer_top = if self.portrait {
            self.floating_bar().min.y
        } else {
            self.finish_button().min.y
        };
        let available = footer_top - 12.0 - self.tableau_y() - CARD_HEIGHT;
        let covered_max: f32 = if self.portrait { 38.0 } else { 21.0 };

        // Compress the face-down cards first to preserve space for ranks.
        let revealed_step = self
            .revealed_step()
            .min((available - covered * 4.0) / revealed.max(1.0));
        let covered_step =
            covered_max.min((available - revealed * revealed_step) / covered.max(1.0));
        pile.iter()
            .enumerate()
            .scan(self.tableau_y(), move |y, (index, entry)| {
                let height = if index == gaps {
                    CARD_HEIGHT
                } else if entry.face_up {
                    revealed_step
                } else {
                    covered_step
                };
                let top = *y;
                *y += height;
                Some((top, height))
            })
    }
}

#[cfg(test)]
mod tests {
    use paciencia::game::{Card, Rank, Suit};

    use super::*;

    #[test]
    fn fits_seven_columns_on_phones_tablets_and_desktops() {
        for viewport in [
            Vec2::new(320.0, 568.0),
            Vec2::new(390.0, 844.0),
            Vec2::new(768.0, 1024.0),
            Vec2::new(1080.0, 760.0),
        ] {
            let (layout, scale) = BoardLayout::fit(viewport);
            let rendered = layout.size() * scale;
            assert!(rendered.cmplt(viewport).all());
            assert_eq!(layout.is_portrait(), viewport.y > viewport.x);
            assert!(layout.column_x(6) + CARD_WIDTH <= layout.size().x - layout.padding());
            assert!(layout.piles_y() + CARD_HEIGHT < layout.tableau_y());
            let undo = layout.control(Control::Undo, false);
            let new_game = layout.control(Control::NewGame, false);
            if layout.is_portrait() {
                assert!(layout.floating_bar().contains(new_game.center()));
            } else {
                assert!(undo.max.x < new_game.min.x);
                assert!(new_game.max.y < layout.piles_y());
            }
            assert!(new_game.max.x <= layout.size().x - layout.padding());
            assert!(undo.max.y < layout.piles_y());
            let panel = layout.victory_panel();
            for button in layout.controls(true) {
                let bounds = layout.control(button, true);
                assert!(panel.contains(bounds.min) && panel.contains(bounds.max));
            }
            if layout.is_portrait() {
                assert!((viewport.y - rendered.y - 12.0).abs() < 0.1);
            }
        }
    }

    #[test]
    fn portrait_phone_reserves_the_middle_of_the_bar_for_auto_finish() {
        let (layout, _) = BoardLayout::fit(Vec2::new(390., 844.));
        let new = layout.control(Control::NewGame, false);
        let hint = layout.control(Control::Hint, false);
        let undo = layout.control(Control::Undo, false);
        let finish = layout.finish_button();
        assert!(new.max.x < finish.min.x && finish.max.x < hint.min.x);
        assert_eq!(new.min.y, finish.min.y);
        assert_eq!(hint.max.y, finish.max.y);
        assert_eq!(undo.max.x, layout.size().x - layout.padding());
        assert!(undo.max.y < layout.piles_y());
        assert!(!layout.controls(true).any(|c| c == Control::Hint));
        let bar = layout.floating_bar();
        assert!(bar.min.x > 0. && bar.max.x < layout.size().x && bar.max.y < layout.size().y);
        assert!(bar.contains(new.min) && bar.contains(hint.max));
    }

    #[test]
    fn toolbar_waits_for_the_deal_only_in_portrait() {
        use super::super::draw_toolbar;
        for (portrait, ready, expected) in [
            (true, false, 1),
            (true, true, 3),
            (false, false, 3),
            (false, true, 3),
        ] {
            let viewport = if portrait {
                Vec2::new(390., 844.)
            } else {
                Vec2::new(844., 390.)
            };
            let (layout, _) = BoardLayout::fit(viewport);
            let mut app = App::new();
            app.add_systems(Startup, move |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(|ui| {
                    draw_toolbar(ui, layout, &Handle::default(), 0, ready);
                });
            });
            app.update();
            let mut buttons = app.world_mut().query::<&Text>();
            assert_eq!(
                buttons
                    .iter(app.world())
                    .filter(|t| matches!(t.0.as_str(), "Nova Partida" | "Dica" | "Desfazer"))
                    .count(),
                expected
            );
            if !portrait {
                let hint = layout.control(Control::Hint, false);
                let undo = layout.control(Control::Undo, false);
                assert!(hint.max.x < undo.min.x);
                assert_eq!(hint.min.y, undo.min.y);
            }
        }
    }

    #[test]
    fn tall_phone_uses_the_extra_height_to_open_card_fans() {
        let (portrait, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let landscape = BoardLayout::default();
        let pile: Vec<_> = (0..19)
            .map(|index| TableauCard {
                card: Card {
                    rank: Rank::King,
                    suit: Suit::Clubs,
                },
                face_up: index >= 6,
            })
            .collect();

        let (_, portrait_revealed) = portrait.column(&pile).nth(6).unwrap();
        let (_, landscape_revealed) = landscape.column(&pile).nth(6).unwrap();
        assert!(portrait_revealed > landscape_revealed);
        for layout in [portrait, landscape] {
            assert!(
                layout
                    .column(&pile)
                    .all(|(top, height)| { height > 0.0 && top + height <= layout.hint_y() })
            );
        }
    }
}
