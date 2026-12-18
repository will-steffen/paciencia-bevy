use super::{Game, MoveDestination as To, MoveSource as From, Suit};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Stock,
    Move(From, To),
}

impl Action {
    pub fn apply(self, game: &mut Game) -> bool {
        match self {
            Self::Stock => game.advance_stock(),
            Self::Move(from, to) => game.move_cards(from, to),
        }
    }
}

impl Game {
    pub fn can_finish(&self) -> bool {
        !self.is_won() && self.tableau.iter().flatten().all(|c| c.face_up)
    }

    /// Iterative deepening over extra actions. Each unbanked card needs
    /// one foundation move and each stock card needs at least one draw.
    pub fn shortest_finish(&self) -> Option<Vec<Action>> {
        if !self.can_finish() {
            return None;
        }
        let mut path = Vec::new();
        let mut visited = HashMap::new();
        // An exposed tableau is made of descending runs. At least one
        // lowest outstanding rank can always be banked within one pass.
        let bound = (self.stock.len() + self.waste.len() + 1) * 52;
        for extra in blocked(self)..=bound {
            visited.clear();
            if search(self, extra, &mut path, &mut visited) {
                return Some(path);
            }
        }
        None
    }
}

// Equivalent column permutations share one key. The remaining cards
// fit in 52 bytes plus boundaries and the four foundation heights.
pub(super) fn key(game: &Game) -> [u8; 64] {
    let mut out = [0u8; 64];
    let mut columns = game.tableau.each_ref();
    let id = |c: super::Card| c.suit as u8 * 13 + c.rank as u8;
    columns.sort_unstable_by_key(|p| p.last().map_or(0, |c| id(c.card)));
    let mut i = 0;
    for pile in columns {
        for c in pile {
            out[i] = id(c.card) | if c.face_up { 0 } else { 0x80 };
            i += 1;
        }
        i += 1;
    }
    for c in &game.stock {
        out[i] = id(*c);
        i += 1;
    }
    i += 1;
    for c in &game.waste {
        out[i] = id(*c);
        i += 1;
    }
    for (dst, p) in out[60..].iter_mut().zip(&game.foundations) {
        *dst = p.len() as u8;
    }
    out
}

// Each waste card above a smaller card of its own suit must either be
// parked or drawn again: it cannot go directly to its foundation.
fn blocked(game: &Game) -> usize {
    let mut lowest = [14u8; 4];
    let mut n = 0;
    for card in &game.waste {
        let low = &mut lowest[card.suit as usize];
        if (card.rank as u8) > *low {
            n += 1;
        } else {
            *low = card.rank as u8;
        }
    }
    n
}

fn bank_moves(game: &Game) -> impl Iterator<Item = Action> + '_ {
    let tops = game.tableau.iter().enumerate().filter_map(|(column, p)| {
        let top = p.last()?;
        Some((
            From::Tableau {
                column,
                first_card: p.len() - 1,
            },
            top.card,
        ))
    });
    game.waste
        .last()
        .map(|c| (From::Waste, *c))
        .into_iter()
        .chain(tops)
        .filter_map(|(from, c)| {
            let to = To::Foundation(c.suit);
            game.can_move(from, to).then_some(Action::Move(from, to))
        })
}

fn search(
    game: &Game,
    extra: usize,
    path: &mut Vec<Action>,
    visited: &mut HashMap<[u8; 64], usize>,
) -> bool {
    if game.is_won() {
        return true;
    }
    let required = blocked(game);
    if required > extra {
        return false;
    }
    let state = key(game);
    if visited.get(&state).is_some_and(|&seen| seen >= extra) {
        return false;
    }
    // Bound cache memory on phones. Eviction only costs repeated work.
    if visited.len() >= 100_000 {
        visited.clear();
    }
    visited.insert(state, extra);
    let mut attempt = |action: Action, cost: usize| {
        if cost > extra {
            return false;
        }
        let mut next = game.clone();
        if !action.apply(&mut next) {
            return false;
        }
        path.push(action);
        if search(&next, extra - cost, path, visited) {
            return true;
        }
        path.pop();
        false
    };
    // With no spare transfers, immediately banking an eligible top can
    // only expose more cards. There is no reason to keep it as a landing spot.
    if extra == 0 || (game.stock.is_empty() && game.waste.is_empty()) {
        if let Some(action) = bank_moves(game).next() {
            return attempt(action, 0);
        }
        return !game.stock.is_empty() && attempt(Action::Stock, 0);
    }
    for action in bank_moves(game) {
        if attempt(action, 0) {
            return true;
        }
    }
    // Recycling costs one click and puts every waste card back in the stock.
    let cost = if game.stock.is_empty() {
        game.waste.len() + 1
    } else {
        0
    };
    if attempt(Action::Stock, cost) {
        return true;
    }
    let empty = game.tableau.iter().position(Vec::is_empty);
    let mut transfer = |from, cost| {
        for i in 0..7 {
            if game.tableau[i].is_empty()
                && (empty != Some(i) || matches!(from, From::Tableau { first_card: 0, .. }))
            {
                continue;
            }
            let to = To::Tableau(i);
            if game.can_move(from, to) && attempt(Action::Move(from, to), cost) {
                return true;
            }
        }
        false
    };
    if !game.waste.is_empty() && transfer(From::Waste, 1) {
        return true;
    }
    if extra > required {
        for (column, p) in game.tableau.iter().enumerate() {
            for first_card in 0..p.len() {
                if transfer(From::Tableau { column, first_card }, 1) {
                    return true;
                }
            }
        }
        // Taking a foundation card back costs a move now and another to replace it.
        if extra >= required + 2 {
            for s in Suit::ALL {
                if transfer(From::Foundation(s), 2) {
                    return true;
                }
            }
        }
    }
    false
}
