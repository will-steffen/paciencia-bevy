use super::{Card, Game, MoveDestination as To, MoveSource as From, Rank};
use rand::Rng;

const BUDGET: usize = 128;
const ATTEMPTS: usize = 24;

// One transfer, preceded by the exact number of draws and recycles.
#[derive(Clone, Copy, Debug)]
struct Step {
    draws: usize,
    from: From,
    to: To,
}

impl Step {
    fn apply(self, game: &mut Game) -> bool {
        (0..self.draws).all(|_| game.advance_stock()) && game.move_cards(self.from, self.to)
    }
}

fn verified(game: &Game, steps: &[Step]) -> bool {
    let mut replay = game.clone();
    steps.iter().all(|s| s.apply(&mut replay)) && replay.is_won()
}

pub(super) fn deal(rng: &mut impl Rng) -> Game {
    for _ in 0..ATTEMPTS {
        let game = Game::shuffled(rng);
        if solve(&game, BUDGET).is_some_and(|s| verified(&game, &s)) {
            return game;
        }
    }
    fallback(rng)
}

fn fallback(rng: &mut impl Rng) -> Game {
    let mut game = Game::shuffled(rng);
    // With lower ranks nearer the top, a lowest remaining rank is
    // always exposed or reachable by drawing. Keep the stock random.
    for pile in &mut game.tableau {
        pile.sort_by_key(|entry| std::cmp::Reverse(entry.card.rank as u8));
        let last = pile.len() - 1;
        for (i, entry) in pile.iter_mut().enumerate() {
            entry.face_up = i == last;
        }
    }
    let steps = solve(&game, 52).expect("ordered columns admit direct foundation moves");
    assert!(verified(&game, &steps));
    game
}

// With single draws and unlimited recycling each remaining card is
// accessible. Enumerate it once rather than searching through draw loops.
fn reachable(game: &Game) -> impl Iterator<Item = (usize, Card)> + '_ {
    let current = game.waste.last().copied().map(|card| (0, card));
    let fresh = game
        .stock
        .iter()
        .rev()
        .copied()
        .enumerate()
        .map(|(i, c)| (i + 1, c));
    let recycled = game
        .waste
        .iter()
        .copied()
        .take(game.waste.len().saturating_sub(1))
        .enumerate()
        .map(|(i, c)| (game.stock.len() + 2 + i, c));
    current.into_iter().chain(fresh).chain(recycled)
}

fn ready(game: &Game, card: Card) -> bool {
    game.foundations[card.suit as usize].len() + 1 == card.rank as usize
}

fn foundation(game: &Game) -> Option<Step> {
    for (column, pile) in game.tableau.iter().enumerate() {
        if let Some(top) = pile.last()
            && ready(game, top.card)
        {
            let from = From::Tableau {
                column,
                first_card: pile.len() - 1,
            };
            return Some(Step {
                draws: 0,
                from,
                to: To::Foundation(top.card.suit),
            });
        }
    }
    reachable(game).find_map(|(draws, card)| {
        ready(game, card).then_some(Step {
            draws,
            from: From::Waste,
            to: To::Foundation(card.suit),
        })
    })
}

fn transfers(game: &Game) -> Vec<Step> {
    let mut options = Vec::new();
    let empty = game.tableau.iter().position(Vec::is_empty);
    for (column, pile) in game.tableau.iter().enumerate() {
        for first_card in (0..pile.len()).rev() {
            if !pile[first_card].face_up {
                break;
            }
            // Split a visible run only to release a foundation card.
            if first_card > 0
                && pile[first_card - 1].face_up
                && !ready(game, pile[first_card - 1].card)
            {
                continue;
            }
            let from = From::Tableau { column, first_card };
            for (i, dest) in game.tableau.iter().enumerate() {
                if dest.is_empty() && (first_card == 0 || empty != Some(i)) {
                    continue;
                }
                let to = To::Tableau(i);
                if game.can_move(from, to) {
                    options.push(Step { draws: 0, from, to });
                }
            }
        }
    }
    for (draws, card) in reachable(game) {
        for (i, dest) in game.tableau.iter().enumerate() {
            let fits = match dest.last() {
                Some(top) => card.can_stack_on(top.card),
                None => card.rank == Rank::King && empty == Some(i),
            };
            if fits {
                options.push(Step {
                    draws,
                    from: From::Waste,
                    to: To::Tableau(i),
                });
            }
        }
    }
    options
}

// Bounded depth-first search. Greedy foundations and pruning can miss
// wins, so None means "unproven". The stack lives on the heap on Android.
fn solve(initial: &Game, budget: usize) -> Option<Vec<Step>> {
    let mut game = initial.clone();
    let mut path = Vec::new();
    let mut branches = Vec::new();
    for _ in 0..budget {
        if game.is_won() {
            return Some(path);
        }
        let step = if let Some(step) = foundation(&game) {
            step
        } else {
            let options = transfers(&game);
            let mut choices = if options.is_empty() {
                let (snapshot, length, remaining) = branches.pop()?;
                path.truncate(length);
                game = snapshot;
                remaining
            } else {
                options.into_iter()
            };
            let step = choices.next()?;
            if choices.len() > 0 {
                branches.push((game.clone(), path.len(), choices));
            }
            step
        };
        if !step.apply(&mut game) {
            return None;
        }
        path.push(step);
    }
    game.is_won().then_some(path)
}

pub(super) fn winning_hint(game: &Game) -> Option<super::Action> {
    let path = solve(game, BUDGET)?;
    let step = path.first()?;
    Some(if step.draws > 0 {
        super::Action::Stock
    } else {
        super::Action::Move(step.from, step.to)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::SmallRng};

    #[test]
    fn auto_finish_replays_after_the_last_flip() {
        for seed in 0..40 {
            let mut game = Game::deal(&mut SmallRng::seed_from_u64(seed));
            assert!(game.shortest_finish().is_none());
            let steps = solve(&game, BUDGET).unwrap();
            for s in steps {
                assert!(s.apply(&mut game));
                if game.can_finish() {
                    break;
                }
            }
            let path = game.shortest_finish().unwrap();
            for a in path {
                assert!(a.apply(&mut game));
            }
            assert!(game.is_won());
        }
    }
    #[test]
    fn rejects_a_full_deal_with_all_aces_trapped() {
        use super::super::{Suit, TableauCard};
        // Seven black tops, ranks 2..8. No available red card fits them.
        let mut game = Game::shuffled(&mut SmallRng::seed_from_u64(12));
        let mut deck: Vec<_> = game
            .tableau
            .iter()
            .flatten()
            .map(|e| e.card)
            .chain(game.stock.drain(..))
            .collect();
        for (i, pile) in game.tableau.iter_mut().enumerate() {
            let pos = deck
                .iter()
                .position(|c| c.suit == Suit::Clubs && c.rank as usize == i + 2)
                .unwrap();
            *pile.last_mut().unwrap() = TableauCard {
                card: deck.swap_remove(pos),
                face_up: true,
            };
        }
        deck.sort_by_key(|c| c.rank == Rank::Ace || (c.suit.is_red() && c.rank as u8 <= 7));
        for entry in game.tableau.iter_mut().flatten().filter(|e| !e.face_up) {
            entry.card = deck.pop().unwrap();
        }
        game.stock = deck;
        assert_eq!(game.stock.len(), 24);
        for _ in 0..25 {
            assert!(game.is_stuck());
            assert!(game.automatic_destination(From::Waste).is_none());
            game.advance_stock();
        }
        assert!(solve(&game, BUDGET).is_none());
    }
    #[test]
    fn deals_replay_to_victory() {
        for seed in 0..100 {
            let game = Game::deal(&mut SmallRng::seed_from_u64(seed));
            let steps = solve(&game, BUDGET).unwrap();
            assert!(verified(&game, &steps), "seed {seed}");
            assert!(!verified(&game, &steps[..steps.len() - 1]));
        }
    }

    #[test]
    fn fallback_is_legal_and_winnable() {
        for seed in 0..32 {
            let game = fallback(&mut SmallRng::seed_from_u64(seed));
            assert_eq!(game.stock.len(), 24);
            for pile in &game.tableau {
                assert_eq!(pile.iter().filter(|e| e.face_up).count(), 1);
                assert!(pile.last().unwrap().face_up);
            }
            assert!(verified(&game, &solve(&game, 52).unwrap()));
        }
    }

    #[test]
    fn reachable_counts_draws_and_recycling_exactly() {
        let mut game = Game::shuffled(&mut SmallRng::seed_from_u64(1));
        for _ in 0..=24 {
            assert_eq!(reachable(&game).count(), 24);
            for (draws, expected) in reachable(&game) {
                let mut copy = game.clone();
                for _ in 0..draws {
                    assert!(copy.advance_stock());
                }
                assert_eq!(copy.waste.last(), Some(&expected));
            }
            game.advance_stock();
        }
    }

    #[test]
    fn search_limit_never_accepts_an_unfinished_game() {
        let game = Game::shuffled(&mut SmallRng::seed_from_u64(42));
        assert!(solve(&game, 1).is_none());
        assert!(!verified(&game, &[]));
    }

    #[test]
    #[ignore = "local timing and search coverage"]
    fn sample_search() {
        let mut rng = SmallRng::seed_from_u64(99);
        let start = std::time::Instant::now();
        let count = (0..1000)
            .filter(|_| {
                let game = Game::shuffled(&mut rng);
                solve(&game, BUDGET).is_some_and(|s| verified(&game, &s))
            })
            .count();
        eprintln!("{count}/1000 random deals solved in {:?}", start.elapsed());
    }
}
