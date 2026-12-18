use super::{Action, Game, MoveDestination as To, MoveSource as From, Suit, finish, solver};
use std::collections::{HashSet, VecDeque};

impl Game {
    /// Prefer verified winning continuations, then local progress. A hint
    /// describes just the first action, including a single draw or recycle.
    pub fn hint(&self, previous: Option<Action>, history: &[Game]) -> Option<Action> {
        if self.is_won() {
            return None;
        }
        let mut seen = HashSet::from([finish::key(self)]);
        let mut best = self.foundations.each_ref().map(Vec::len);
        let covered = self.covered_count();
        for old in history.iter().rev().take(64) {
            if old.covered_count() != covered {
                break;
            }
            seen.insert(finish::key(old));
            for (high, pile) in best.iter_mut().zip(&old.foundations) {
                *high = (*high).max(pile.len());
            }
        }
        let mut queue = VecDeque::from([(self.clone(), None, 0)]);
        let mut choices = Vec::new();
        // A future waste card can be reached by a series of stock taps.
        // Only recommend the stock if playing that card leads to progress.
        let mut drawn = self.clone();
        for _ in 0..self.stock.len() + self.waste.len() {
            if !drawn.advance_stock() {
                break;
            }
            if drawn.automatic_destination(From::Waste).is_some() {
                queue.push_back((drawn.clone(), Some(Action::Stock), 0));
            }
        }
        // Avoid expanding a full game tree on the input thread. Stop exploring a
        // branch as soon as it reveals a card or advances a foundation.
        for _ in 0..96 {
            let Some((position, first, depth)) = queue.pop_front() else {
                break;
            };
            for action in position.hint_actions() {
                if first == Some(Action::Stock)
                    && depth == 0
                    && !matches!(action, Action::Move(From::Waste, _))
                {
                    continue;
                }
                let first = first.unwrap_or(action);
                if choices.iter().any(|&(_, a)| a == first) {
                    continue;
                }
                let mut next = position.clone();
                if !action.apply(&mut next) || !seen.insert(finish::key(&next)) {
                    continue;
                }
                let reveal = next.covered_count() < covered;
                let advance = matches!(action,Action::Move(_,To::Foundation(s)) if next.foundations[s as usize].len() > best[s as usize]);
                if reveal || advance {
                    let priority = match (first, reveal, depth) {
                        (Action::Stock, _, _) => 4,
                        (_, true, 0) => 0,
                        (_, true, _) => 1,
                        (_, false, 0) => 2,
                        _ => 3,
                    };
                    choices.push((priority, first));
                } else if depth < 3 {
                    queue.push_back((next, Some(first), depth + 1));
                }
            }
        }
        choices.sort_by_key(|&(rank, _)| rank);
        let mut hints = Vec::new();
        // Try higher priority alternatives to the greedy solver (e.g. opening
        // a column before banking an ace), keeping the search bounded.
        let winning = solver::winning_hint(self);
        for &(_, action) in choices.iter().take(4) {
            let mut next = self.clone();
            if Some(action) == winning
                || (action.apply(&mut next)
                    && (next.is_won() || solver::winning_hint(&next).is_some()))
            {
                hints.push(action);
            }
        }
        if let Some(action) = winning
            && !hints.contains(&action)
        {
            hints.push(action);
        }
        if hints.is_empty() {
            hints.extend(choices.into_iter().map(|(_, action)| action));
        }

        let index = hints
            .iter()
            .position(|&a| Some(a) == previous)
            .map_or(0, |i| i + 1);
        hints.get(index).or(hints.first()).copied()
    }

    fn hint_actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut add = |from| {
            let Some((card, count)) = self.movable_stack(from) else {
                return;
            };
            let bank = To::Foundation(card.suit);
            if count == 1 && self.can_move(from, bank) {
                actions.push(Action::Move(from, bank));
            }
            let mut empty = false;
            for (i, pile) in self.tableau.iter().enumerate() {
                if pile.is_empty() {
                    if empty || matches!(from, From::Tableau { first_card: 0, .. }) {
                        continue;
                    }
                    empty = true;
                }
                if self.can_move(from, To::Tableau(i)) {
                    actions.push(Action::Move(from, To::Tableau(i)));
                }
            }
        };
        for (column, pile) in self.tableau.iter().enumerate() {
            for first_card in (0..pile.len()).rev().take_while(|&i| pile[i].face_up) {
                add(From::Tableau { column, first_card });
            }
        }
        add(From::Waste);
        for suit in Suit::ALL {
            add(From::Foundation(suit));
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::SmallRng};

    #[test]
    fn following_hints_completes_sample_deals_without_loops() {
        for seed in 0..5 {
            let mut game = Game::deal(&mut SmallRng::seed_from_u64(seed));
            let mut history = Vec::new();
            for _ in 0..300 {
                if game.is_won() {
                    break;
                }
                let action = game.hint(None, &history).unwrap();
                history.push(game.clone());
                assert!(action.apply(&mut game));
            }
            assert!(game.is_won(), "seed {seed}");
        }
    }
}
