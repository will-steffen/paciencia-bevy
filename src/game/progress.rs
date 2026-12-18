use super::{Game, MoveDestination as To, MoveSource as From, Suit, finish};
use std::collections::HashSet;

// This is a reachability check, separate from the greedy deal solver.
// A failed attempt to solve a game is never proof that it is stuck.
const MAX_POSITIONS: usize = 8192;

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Searching,
    Possible,
    Stuck,
    Inconclusive,
}

pub struct ProgressCheck {
    best: [usize; 4],
    stack: Vec<Game>,
    seen: HashSet<[u8; 64]>,
}

impl Game {
    pub fn covered_count(&self) -> usize {
        self.tableau.iter().flatten().filter(|c| !c.face_up).count()
    }

    pub fn is_stuck(&self) -> bool {
        let mut check = ProgressCheck::new(self, self.foundations.each_ref().map(Vec::len));
        loop {
            match check.step() {
                Progress::Searching => continue,
                Progress::Stuck => return true,
                _ => return false,
            }
        }
    }
}

impl ProgressCheck {
    pub fn new(game: &Game, best: [usize; 4]) -> Self {
        // Draw one, unlimited recycling: any remaining stock or waste card
        // can become the waste top without changing the rest of the board.
        let mut root = game.clone();
        root.stock.append(&mut root.waste);
        root.stock
            .sort_unstable_by_key(|c| (c.suit as u8, c.rank as u8));
        Self {
            best,
            seen: HashSet::from([finish::key(&root)]),
            stack: vec![root],
        }
    }

    // Expand one node so the caller can share the work across frames.
    pub fn step(&mut self) -> Progress {
        let Some(mut game) = self.stack.pop() else {
            return Progress::Stuck;
        };
        if game.is_won() {
            return Progress::Possible;
        }
        for (column, pile) in game.tableau.iter().enumerate() {
            for first_card in (0..pile.len()).rev() {
                if !pile[first_card].face_up {
                    break;
                }
                let source = From::Tableau { column, first_card };
                let reveals = first_card > 0 && !pile[first_card - 1].face_up;
                if self.explore(&game, source, reveals) {
                    return Progress::Possible;
                }
            }
        }
        for suit in Suit::ALL {
            if self.explore(&game, From::Foundation(suit), false) {
                return Progress::Possible;
            }
        }
        for i in 0..game.stock.len() {
            let card = game.stock.remove(i);
            game.waste.push(card);
            if self.explore(&game, From::Waste, false) {
                return Progress::Possible;
            }
            game.waste.pop();
            game.stock.insert(i, card);
        }
        if self.seen.len() >= MAX_POSITIONS {
            Progress::Inconclusive
        } else if self.stack.is_empty() {
            Progress::Stuck
        } else {
            Progress::Searching
        }
    }

    fn explore(&mut self, game: &Game, from: From, reveals: bool) -> bool {
        let Some((card, count)) = game.movable_stack(from) else {
            return false;
        };
        let foundation = (count == 1 && !matches!(from, From::Foundation(_)))
            .then_some(To::Foundation(card.suit));
        let mut tried_empty = false;
        for to in foundation.into_iter().chain((0..7).map(To::Tableau)) {
            if let To::Tableau(i) = to
                && game.tableau[i].is_empty()
            {
                // Empty columns are interchangeable. Moving an entire king
                // pile into one only permutes columns.
                if tried_empty || matches!(from, From::Tableau { first_card: 0, .. }) {
                    continue;
                }
                tried_empty = true;
            }
            if !game.can_move(from, to) {
                continue;
            }
            let advances = matches!(to, To::Foundation(s)
                if game.foundations[s as usize].len() >= self.best[s as usize]);
            if reveals || advances {
                return true;
            }
            let mut next = game.clone();
            if next.move_cards(from, to) && self.seen.insert(finish::key(&next)) {
                self.stack.push(next);
            }
        }
        false
    }
}
