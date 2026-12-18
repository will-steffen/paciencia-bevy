mod finish;
mod hint;
mod progress;
pub use progress::{Progress, ProgressCheck};
mod solver;
pub use finish::Action;

use bevy::prelude::Resource;
use rand::{Rng, seq::SliceRandom};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Suit {
    Clubs,
    Diamonds,
    Hearts,
    Spades,
}

impl Suit {
    pub const ALL: [Self; 4] = [Self::Clubs, Self::Diamonds, Self::Hearts, Self::Spades];

    fn is_red(self) -> bool {
        matches!(self, Self::Diamonds | Self::Hearts)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rank {
    Ace = 1,
    Two,
    Three,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    Nine,
    Ten,
    Jack,
    Queen,
    King,
}

impl Rank {
    const ALL: [Self; 13] = [
        Self::Ace,
        Self::Two,
        Self::Three,
        Self::Four,
        Self::Five,
        Self::Six,
        Self::Seven,
        Self::Eight,
        Self::Nine,
        Self::Ten,
        Self::Jack,
        Self::Queen,
        Self::King,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Card {
    pub suit: Suit,
    pub rank: Rank,
}

impl Card {
    fn can_stack_on(self, parent: Self) -> bool {
        self.suit.is_red() != parent.suit.is_red() && self.rank as u8 + 1 == parent.rank as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableauCard {
    pub card: Card,
    pub face_up: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveSource {
    Waste,
    Tableau { column: usize, first_card: usize },
    Foundation(Suit),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveDestination {
    Tableau(usize),
    Foundation(Suit),
}

/// The last element of each pile is its top card.
#[derive(Clone, Debug, PartialEq, Eq, Resource)]
pub struct Game {
    pub tableau: [Vec<TableauCard>; 7],
    pub stock: Vec<Card>,
    pub waste: Vec<Card>,
    /// In order of clubs, diamonds, hearts, and spades.
    pub foundations: [Vec<Card>; 4],
}

impl Game {
    pub fn deal(rng: &mut impl Rng) -> Self {
        solver::deal(rng)
    }

    fn shuffled(rng: &mut impl Rng) -> Self {
        let mut deck = Vec::with_capacity(52);
        for suit in Suit::ALL {
            for rank in Rank::ALL {
                deck.push(Card { suit, rank });
            }
        }
        deck.shuffle(rng);

        let mut tableau = std::array::from_fn(|_| Vec::new());
        for first_column in 0..tableau.len() {
            for (index, column) in tableau.iter_mut().enumerate().skip(first_column) {
                column.push(TableauCard {
                    card: deck.pop().expect("a full deck has 28 tableau cards"),
                    face_up: index == first_column,
                });
            }
        }

        Self {
            tableau,
            stock: deck,
            waste: Vec::new(),
            foundations: std::array::from_fn(|_| Vec::new()),
        }
    }

    /// Draws one card, or recycles the waste if the stock was already empty.
    pub fn advance_stock(&mut self) -> bool {
        if let Some(card) = self.stock.pop() {
            self.waste.push(card);
        } else if !self.waste.is_empty() {
            self.stock.append(&mut self.waste);
            self.stock.reverse();
        } else {
            return false;
        }
        true
    }

    pub fn can_move(&self, source: MoveSource, destination: MoveDestination) -> bool {
        if self.is_won() {
            return false;
        }
        let Some((card, count)) = self.movable_stack(source) else {
            return false;
        };

        match destination {
            MoveDestination::Tableau(column) => {
                if matches!(source, MoveSource::Tableau { column: from, .. } if from == column) {
                    return false;
                }
                let Some(pile) = self.tableau.get(column) else {
                    return false;
                };
                match pile.last() {
                    Some(top) => top.face_up && card.can_stack_on(top.card),
                    None => card.rank == Rank::King,
                }
            }
            MoveDestination::Foundation(suit) => {
                count == 1
                    && card.suit == suit
                    && match self.foundations[suit as usize].last() {
                        Some(top) => card.rank as u8 == top.rank as u8 + 1,
                        None => card.rank == Rank::Ace,
                    }
            }
        }
    }

    pub fn automatic_destination(&self, source: MoveSource) -> Option<MoveDestination> {
        let (card, _) = self.movable_stack(source)?;
        let foundation = MoveDestination::Foundation(card.suit);
        if self.can_move(source, foundation) {
            return Some(foundation);
        }

        (0..self.tableau.len())
            .rev()
            .map(MoveDestination::Tableau)
            .find(|&destination| self.can_move(source, destination))
    }

    pub fn move_cards(&mut self, source: MoveSource, destination: MoveDestination) -> bool {
        if !self.can_move(source, destination) {
            return false;
        }

        let mut cards = match source {
            MoveSource::Waste => vec![TableauCard {
                card: self.waste.pop().expect("validated waste card"),
                face_up: true,
            }],
            MoveSource::Tableau { column, first_card } => {
                let pile = &mut self.tableau[column];
                let cards = pile.split_off(first_card);
                if let Some(top) = pile.last_mut() {
                    top.face_up = true;
                }
                cards
            }
            MoveSource::Foundation(suit) => vec![TableauCard {
                card: self.foundations[suit as usize]
                    .pop()
                    .expect("validated foundation card"),
                face_up: true,
            }],
        };

        match destination {
            MoveDestination::Tableau(column) => self.tableau[column].append(&mut cards),
            MoveDestination::Foundation(suit) => {
                self.foundations[suit as usize].push(cards[0].card);
            }
        }
        true
    }

    pub fn is_won(&self) -> bool {
        self.foundations
            .iter()
            .all(|pile| pile.len() == Rank::ALL.len())
    }

    fn movable_stack(&self, source: MoveSource) -> Option<(Card, usize)> {
        match source {
            MoveSource::Waste => Some((*self.waste.last()?, 1)),
            MoveSource::Foundation(suit) => Some((*self.foundations[suit as usize].last()?, 1)),
            MoveSource::Tableau { column, first_card } => {
                let cards = self.tableau.get(column)?.get(first_card..)?;
                let first = cards.first()?;
                if cards.iter().all(|entry| entry.face_up)
                    && cards
                        .windows(2)
                        .all(|pair| pair[1].card.can_stack_on(pair[0].card))
                {
                    Some((first.card, cards.len()))
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use rand::{SeedableRng, rngs::SmallRng};

    use super::{Card, Game, MoveDestination, MoveSource, Rank, Suit, TableauCard};

    fn empty_game() -> Game {
        Game {
            tableau: std::array::from_fn(|_| Vec::new()),
            stock: Vec::new(),
            waste: Vec::new(),
            foundations: std::array::from_fn(|_| Vec::new()),
        }
    }

    fn card(rank: Rank, suit: Suit) -> Card {
        Card { rank, suit }
    }

    fn face_up(rank: Rank, suit: Suit) -> TableauCard {
        TableauCard {
            card: card(rank, suit),
            face_up: true,
        }
    }

    fn tableau_source(column: usize, first_card: usize) -> MoveSource {
        MoveSource::Tableau { column, first_card }
    }

    fn card_inventory(game: &Game) -> HashMap<Card, usize> {
        let mut counts = HashMap::new();
        for card in game
            .tableau
            .iter()
            .flatten()
            .map(|entry| &entry.card)
            .chain(&game.stock)
            .chain(&game.waste)
            .chain(game.foundations.iter().flatten())
        {
            *counts.entry(*card).or_insert(0) += 1;
        }
        counts
    }

    #[test]
    fn full_deck_with_only_a_reversible_transfer_is_stuck() {
        // Both black eights can hold the red seven. All aces, red nines
        // and the cards needed to move the other exposed cards are buried.
        let mut game = empty_game();
        let tops = [
            card(Rank::Eight, Suit::Clubs),
            card(Rank::Eight, Suit::Spades),
            card(Rank::Two, Suit::Clubs),
            card(Rank::Two, Suit::Spades),
            card(Rank::Three, Suit::Clubs),
            card(Rank::Three, Suit::Spades),
            card(Rank::Four, Suit::Clubs),
        ];
        let seven = card(Rank::Seven, Suit::Hearts);
        let mut rest: Vec<_> = Suit::ALL
            .into_iter()
            .flat_map(|s| Rank::ALL.map(|r| card(r, s)))
            .filter(|c| !tops.contains(c) && *c != seven)
            .collect();
        rest.sort_by_key(|c| {
            c.rank == Rank::Ace
                || (c.suit.is_red()
                    && matches!(
                        c.rank,
                        Rank::Two | Rank::Three | Rank::Four | Rank::Seven | Rank::Nine
                    ))
                || (!c.suit.is_red() && c.rank == Rank::Six)
        });
        for (column, top) in tops.into_iter().enumerate() {
            for _ in 0..column {
                game.tableau[column].push(TableauCard {
                    card: rest.pop().unwrap(),
                    face_up: false,
                });
            }
            game.tableau[column].push(TableauCard {
                card: top,
                face_up: true,
            });
        }
        game.tableau[0].push(TableauCard {
            card: seven,
            face_up: true,
        });
        game.stock = rest;
        assert_eq!(card_inventory(&game).len(), 52);
        let before = game.clone();
        assert!(game.is_stuck());
        assert_eq!(game, before);
        assert!(game.move_cards(tableau_source(0, 1), MoveDestination::Tableau(1)));
        assert!(game.is_stuck());
        assert!(game.move_cards(tableau_source(1, 2), MoveDestination::Tableau(0)));
        assert_eq!(game, before);
    }

    #[test]
    fn clearing_a_column_before_uncovering_a_card_is_progress() {
        let mut game = empty_game();
        for (i, suit) in [
            Suit::Clubs,
            Suit::Diamonds,
            Suit::Spades,
            Suit::Clubs,
            Suit::Hearts,
            Suit::Diamonds,
            Suit::Spades,
        ]
        .into_iter()
        .enumerate()
        {
            game.tableau[i].push(face_up(
                if i == 0 {
                    Rank::Eight
                } else if i == 1 {
                    Rank::Nine
                } else if i == 2 {
                    Rank::King
                } else {
                    Rank::Four
                },
                suit,
            ));
        }
        game.tableau[2].insert(
            0,
            TableauCard {
                card: card(Rank::Ace, Suit::Hearts),
                face_up: false,
            },
        );
        assert!(!game.is_stuck());
        assert!(game.move_cards(tableau_source(0, 0), MoveDestination::Tableau(1)));
        assert!(game.move_cards(tableau_source(2, 1), MoveDestination::Tableau(0)));
        assert_eq!(game.covered_count(), 0);
    }

    #[test]
    fn temporarily_borrowing_a_foundation_card_can_unlock_a_column() {
        let mut game = empty_game();
        game.tableau[0] = vec![
            TableauCard {
                card: card(Rank::Ace, Suit::Clubs),
                face_up: false,
            },
            face_up(Rank::Six, Suit::Clubs),
        ];
        game.tableau[1].push(face_up(Rank::Eight, Suit::Spades));
        game.foundations[Suit::Hearts as usize]
            .extend(Rank::ALL[..7].iter().map(|&r| card(r, Suit::Hearts)));
        assert!(!game.is_stuck());
        assert!(game.move_cards(
            MoveSource::Foundation(Suit::Hearts),
            MoveDestination::Tableau(1)
        ));
        assert!(game.move_cards(tableau_source(0, 1), MoveDestination::Tableau(1)));
        assert_eq!(game.covered_count(), 0);
    }

    #[test]
    fn stuck_checks_the_whole_stock_and_recycled_waste_without_mutation() {
        let mut game = empty_game();
        game.tableau[0].push(face_up(Rank::Seven, Suit::Hearts));
        game.stock = vec![card(Rank::Ace, Suit::Clubs), card(Rank::Ten, Suit::Spades)];
        for _ in 0..3 {
            let snapshot = game.clone();
            assert!(!game.is_stuck());
            assert_eq!(game, snapshot);
            game.advance_stock();
        }
        game.stock.clear();
        game.waste = vec![card(Rank::Ace, Suit::Clubs), card(Rank::Ten, Suit::Spades)];
        assert!(!game.is_stuck());
        game.waste.remove(0);
        assert!(game.is_stuck());
    }

    #[test]
    fn sequences_and_foundation_returns_must_enable_progress() {
        let mut game = empty_game();
        game.tableau[0] = vec![
            face_up(Rank::Seven, Suit::Hearts),
            face_up(Rank::Six, Suit::Clubs),
        ];
        game.tableau[1].push(face_up(Rank::Eight, Suit::Spades));
        assert!(game.is_stuck());
        game.tableau[0].insert(
            0,
            TableauCard {
                card: card(Rank::Nine, Suit::Clubs),
                face_up: false,
            },
        );
        assert!(!game.is_stuck());
        game.tableau[0] = vec![face_up(Rank::Two, Suit::Hearts)];
        game.tableau[1].clear();
        assert!(game.is_stuck());
        game.foundations[0].push(card(Rank::Ace, Suit::Clubs));
        assert!(game.is_stuck());
    }
    #[test]
    fn deals_a_complete_klondike_board() {
        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        assert_eq!(game.tableau.each_ref().map(Vec::len), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(game.stock.len(), 24);
        assert!(game.waste.is_empty());
        assert!(game.foundations.iter().all(Vec::is_empty));

        for column in &game.tableau {
            let (top, covered) = column.split_last().unwrap();
            assert!(top.face_up);
            assert!(covered.iter().all(|card| !card.face_up));
        }

        assert_eq!(card_inventory(&game).len(), 52);
    }

    #[test]
    fn deal_is_reproducible_with_the_same_seed() {
        let first = Game::deal(&mut SmallRng::seed_from_u64(42));
        let repeated = Game::deal(&mut SmallRng::seed_from_u64(42));
        let different = Game::deal(&mut SmallRng::seed_from_u64(43));

        assert_eq!(first, repeated);
        assert_ne!(first, different);
    }

    #[test]
    fn draws_one_card_and_recycles_in_the_original_order() {
        let initial = Game::deal(&mut SmallRng::seed_from_u64(42));
        let mut game = initial.clone();

        for (index, expected) in initial.stock.iter().rev().enumerate() {
            assert!(game.advance_stock());
            assert_eq!(game.waste.len(), index + 1);
            assert_eq!(game.waste.last(), Some(expected));
        }
        assert!(game.stock.is_empty());
        assert_eq!(card_inventory(&game), card_inventory(&initial));

        assert!(game.advance_stock());
        assert_eq!(game, initial);
        assert!(game.advance_stock());
        assert_eq!(game.waste.last(), initial.stock.last());

        let mut empty = empty_game();
        assert!(!empty.advance_stock());
        assert_eq!(empty, empty_game());
    }

    #[test]
    fn moves_a_king_run_to_an_empty_column_and_reveals_the_card_below() {
        let mut game = empty_game();
        game.tableau[0] = vec![
            TableauCard {
                card: card(Rank::Seven, Suit::Hearts),
                face_up: false,
            },
            face_up(Rank::King, Suit::Spades),
            face_up(Rank::Queen, Suit::Hearts),
            face_up(Rank::Jack, Suit::Clubs),
        ];
        game.tableau[2].push(face_up(Rank::Queen, Suit::Diamonds));
        let inventory = card_inventory(&game);

        assert!(game.move_cards(tableau_source(0, 1), MoveDestination::Tableau(1)));
        assert_eq!(game.tableau[0], [face_up(Rank::Seven, Suit::Hearts)]);
        assert_eq!(
            game.tableau[1],
            [
                face_up(Rank::King, Suit::Spades),
                face_up(Rank::Queen, Suit::Hearts),
                face_up(Rank::Jack, Suit::Clubs),
            ]
        );
        assert!(game.move_cards(tableau_source(1, 2), MoveDestination::Tableau(2)));
        assert_eq!(
            game.tableau[2].last(),
            Some(&face_up(Rank::Jack, Suit::Clubs))
        );
        assert_eq!(card_inventory(&game), inventory);
    }

    #[test]
    fn rejects_invalid_moves_without_changing_any_pile() {
        let mut game = empty_game();
        game.tableau[0] = vec![
            TableauCard {
                card: card(Rank::King, Suit::Spades),
                face_up: false,
            },
            face_up(Rank::Queen, Suit::Hearts),
            face_up(Rank::Jack, Suit::Clubs),
        ];
        game.tableau[1].push(face_up(Rank::King, Suit::Diamonds));
        game.tableau[2].push(face_up(Rank::Queen, Suit::Spades));
        game.tableau[3].push(face_up(Rank::King, Suit::Clubs));
        game.foundations[Suit::Hearts as usize].extend(
            Rank::ALL[..Rank::Jack as usize]
                .iter()
                .map(|&rank| card(rank, Suit::Hearts)),
        );
        game.waste.push(card(Rank::Two, Suit::Diamonds));
        let original = game.clone();

        let invalid_moves = [
            (tableau_source(0, 0), MoveDestination::Tableau(4)),
            (tableau_source(0, 1), MoveDestination::Tableau(4)),
            (tableau_source(0, 1), MoveDestination::Tableau(1)),
            (tableau_source(0, 2), MoveDestination::Tableau(2)),
            (tableau_source(0, 2), MoveDestination::Tableau(1)),
            (tableau_source(0, 2), MoveDestination::Tableau(0)),
            (tableau_source(0, 3), MoveDestination::Tableau(2)),
            (tableau_source(99, 0), MoveDestination::Tableau(2)),
            (tableau_source(0, 1), MoveDestination::Tableau(99)),
            (
                tableau_source(0, 1),
                MoveDestination::Foundation(Suit::Hearts),
            ),
            (
                MoveSource::Waste,
                MoveDestination::Foundation(Suit::Diamonds),
            ),
            (
                MoveSource::Foundation(Suit::Clubs),
                MoveDestination::Tableau(1),
            ),
        ];
        for (source, destination) in invalid_moves {
            assert!(
                !game.can_move(source, destination),
                "{source:?} -> {destination:?}"
            );
            assert!(!game.move_cards(source, destination));
            assert_eq!(game, original);
        }
        assert!(game.can_move(tableau_source(0, 1), MoveDestination::Tableau(3)));
    }

    #[test]
    fn builds_foundations_by_suit_and_allows_returning_the_top_card() {
        let mut game = empty_game();
        game.tableau[0] = vec![
            TableauCard {
                card: card(Rank::King, Suit::Spades),
                face_up: false,
            },
            face_up(Rank::Ace, Suit::Hearts),
        ];
        game.tableau[1].push(face_up(Rank::Three, Suit::Clubs));
        game.tableau[2].push(face_up(Rank::Four, Suit::Clubs));
        game.waste.push(card(Rank::Two, Suit::Hearts));
        game.waste.push(card(Rank::Three, Suit::Hearts));
        let inventory = card_inventory(&game);
        let hearts = MoveDestination::Foundation(Suit::Hearts);

        assert!(!game.move_cards(
            tableau_source(0, 1),
            MoveDestination::Foundation(Suit::Diamonds)
        ));
        assert!(game.move_cards(tableau_source(0, 1), hearts));
        assert_eq!(game.tableau[0], [face_up(Rank::King, Suit::Spades)]);
        assert!(!game.move_cards(MoveSource::Waste, hearts)); // Cannot skip the two.

        assert!(game.move_cards(MoveSource::Waste, MoveDestination::Tableau(2)));
        assert!(game.move_cards(MoveSource::Waste, hearts));
        assert_eq!(
            game.foundations[Suit::Hearts as usize],
            [card(Rank::Ace, Suit::Hearts), card(Rank::Two, Suit::Hearts)]
        );
        assert!(game.move_cards(
            MoveSource::Foundation(Suit::Hearts),
            MoveDestination::Tableau(1)
        ));
        assert_eq!(
            game.tableau[1].last(),
            Some(&face_up(Rank::Two, Suit::Hearts))
        );
        assert_eq!(
            game.foundations[Suit::Hearts as usize],
            [card(Rank::Ace, Suit::Hearts)]
        );
        assert!(game.move_cards(tableau_source(1, 1), hearts));

        assert_eq!(card_inventory(&game), inventory);
    }

    #[test]
    fn wins_when_the_last_card_reaches_its_foundation() {
        let mut game = empty_game();
        for suit in Suit::ALL {
            game.foundations[suit as usize].extend(Rank::ALL.map(|rank| card(rank, suit)));
        }
        game.stock
            .push(game.foundations[Suit::Spades as usize].pop().unwrap());
        let inventory = card_inventory(&game);
        assert_eq!(inventory.len(), 52);
        assert!(!game.is_won());
        assert!(game.advance_stock());
        assert!(!game.is_won());
        assert!(game.move_cards(MoveSource::Waste, MoveDestination::Foundation(Suit::Spades)));
        assert!(game.is_won());
        assert!(!game.is_stuck());
        assert_eq!(card_inventory(&game), inventory);
        assert!(!game.move_cards(
            MoveSource::Foundation(Suit::Spades),
            MoveDestination::Tableau(0)
        ));
        assert!(game.is_won());
        assert!(!game.is_stuck());
    }
}
