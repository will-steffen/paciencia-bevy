use std::time::Duration;

use bevy::{input::ButtonState, platform::time::Instant, prelude::*, window::WindowEvent};
use paciencia::game::{Action, Game, MoveDestination, MoveSource, Progress, ProgressCheck, Suit};
use rand::rngs::SmallRng;

use super::{
    Board, BoardLayout, CARD_HEIGHT, CARD_WIDTH, PrimaryWindow,
    layout::{Control, RestartChoice},
};

const MOUSE_DRAG_THRESHOLD: f32 = 6.0;
const TOUCH_DRAG_THRESHOLD: f32 = CARD_WIDTH * 0.10;
const BUTTON_TOUCH_MARGIN: f32 = CARD_HEIGHT * 0.20;
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_secs(1);
const FLIGHT_DURATION: Duration = Duration::from_millis(270);
const DRAW_DURATION: Duration = Duration::from_millis(170);

#[derive(Default, Resource)]
pub(super) struct History {
    moves: Vec<Game>,
    pub(super) gather: Option<Game>,
    next: Option<std::thread::JoinHandle<Game>>,
}

fn fresh_game() -> Game {
    let mut rng: SmallRng = rand::make_rng();
    Game::deal(&mut rng)
}

impl History {
    pub(super) fn prepare_next(&mut self) {
        if self.next.is_none() {
            self.next = std::thread::Builder::new()
                .name("solitaire-deal".into())
                .spawn(fresh_game)
                .ok();
        }
    }

    fn take_next(&mut self) -> Game {
        // Never wait for a running search, even on rapid restarts.
        if self.next.as_ref().is_some_and(|task| task.is_finished()) {
            let ready = self.next.take().and_then(|task| task.join().ok());
            self.prepare_next();
            if let Some(game) = ready {
                return game;
            }
        }
        fresh_game()
    }
    pub(super) fn moves(&self) -> usize {
        self.moves.len()
    }

    fn apply(&mut self, game: &mut Game, action: impl FnOnce(&mut Game) -> bool) -> bool {
        let previous = game.clone();
        if !action(game) {
            return false;
        }
        self.moves.push(previous);
        true
    }

    fn control(&mut self, game: &mut Game, control: Control) {
        match control {
            Control::Hint => {}
            Control::Undo => {
                if let Some(previous) = self.moves.pop() {
                    *game = previous;
                }
            }
            Control::NewGame => {
                let next = self.take_next();
                self.gather = Some(std::mem::replace(game, next));
                self.moves.clear();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prompt {
    Restart,
    Stuck,
}

#[derive(Clone, Copy, Default, PartialEq, Resource)]
pub(super) struct BoardInteraction {
    selected: Option<MoveSource>,
    pub(super) hint: Option<Action>,
    pub(super) no_hint: bool,
    pub(super) stock_pressed: bool,
    pub(super) drag: Option<Drag>,
    pub(super) flight: Option<Flight>,
    pub(super) prompt: Option<Prompt>,
    pub(super) finishing: bool,
}

impl BoardInteraction {
    pub(super) fn active_source(self) -> Option<MoveSource> {
        self.drag.map(|drag| drag.source).or(self.selected)
    }

    fn click(
        &mut self,
        hit: Option<Hit>,
        game: &mut Game,
        history: &mut History,
        layout: BoardLayout,
    ) {
        if self.prompt.is_some() {
            match hit {
                Some(Hit::Restart(RestartChoice::Cancel)) => self.prompt = None,
                Some(Hit::Restart(RestartChoice::Confirm)) => {
                    history.control(game, Control::NewGame);
                    *self = Self::default();
                }
                _ => {}
            }
            return;
        }
        if hit == Some(Hit::Control(Control::Hint)) {
            self.hint = game.hint(self.hint, &history.moves);
            self.no_hint = self.hint.is_none();
            self.selected = match self.hint {
                Some(Action::Move(source, _)) => Some(source),
                _ => None,
            };
            return;
        }
        self.hint = None;
        self.no_hint = false;
        if let Some(Hit::Control(control)) = hit {
            if control == Control::NewGame && !game.is_won() {
                self.prompt = Some(Prompt::Restart);
                return;
            }
            history.control(game, control);
            *self = Self::default();
            return;
        }
        if hit == Some(Hit::Finish) && game.can_finish() {
            *self = Self {
                finishing: true,
                ..Self::default()
            };
            return;
        }
        if hit == Some(Hit::Stock) {
            self.turn_stock(game, history, layout);
            return;
        }

        if let Some(source) = self.selected
            && let Some(destination) = hit.and_then(Hit::destination)
            && self.fly_move(game, history, layout, source, destination, None)
        {
            self.selected = None;
            return;
        }

        let clicked = hit.and_then(|hit| hit.source(game));
        self.selected = clicked.filter(|&source| Some(source) != self.selected);
    }

    fn hit(self, game: &Game, point: Vec2, layout: BoardLayout) -> Option<Hit> {
        if self.prompt.is_some() {
            RestartChoice::ALL
                .into_iter()
                .find(|&choice| layout.restart_choice(choice).contains(point))
                .map(Hit::Restart)
        } else {
            hit_test(game, point, layout)
        }
    }

    fn button_at(
        self,
        game: &Game,
        point: Vec2,
        layout: BoardLayout,
        touch: bool,
    ) -> Option<(Hit, Rect)> {
        let margin = if touch { BUTTON_TOUCH_MARGIN } else { 0.0 };
        let contains = |rect: Rect| {
            let extra = Vec2::Y * margin;
            Rect::from_corners(rect.min - extra, rect.max + extra).contains(point)
        };
        if self.prompt.is_some() {
            return RestartChoice::ALL.into_iter().find_map(|choice| {
                let rect = layout.restart_choice(choice);
                contains(rect).then_some((Hit::Restart(choice), rect))
            });
        }
        let won = game.is_won();
        for control in layout.controls(won) {
            let rect = layout.control(control, won);
            if contains(rect) {
                return Some((Hit::Control(control), rect));
            }
        }
        let stock = Rect::from_corners(
            Vec2::new(layout.column_x(0), layout.piles_y()),
            Vec2::new(
                layout.column_x(0) + CARD_WIDTH,
                layout.piles_y() + CARD_HEIGHT,
            ),
        );
        if !won && contains(stock) && (!game.stock.is_empty() || !game.waste.is_empty()) {
            return Some((Hit::Stock, stock));
        }
        let rect = layout.finish_button();
        if !won && contains(rect) && game.can_finish() {
            // The extended touch zone must never cover a playable card.
            if !rect.contains(point) && self.hit(game, point, layout).is_some() {
                return None;
            }
            return Some((Hit::Finish, rect));
        }
        None
    }

    // Keep mouse hit testing pixel-precise. A touch can also land in the
    // gap next to a card, or on the unplayable back directly above it.
    fn touch_hit(self, game: &Game, point: Vec2, layout: BoardLayout) -> Option<Hit> {
        if let Some((hit, _)) = self.button_at(game, point, layout, true) {
            return Some(hit);
        }
        let direct = self.hit(game, point, layout);
        if self.prompt.is_some() || game.is_won() {
            return direct;
        }
        match direct {
            Some(Hit::Tableau {
                column,
                card: Some(i),
            }) if !game.tableau[column][i].face_up => {}
            Some(_) => return direct,
            None => {}
        }

        const MARGIN: f32 = CARD_WIDTH * 0.20;
        let mut closest = direct;
        let mut best = f32::INFINITY;
        let mut consider = |hit, x: f32, y: f32, height: f32| {
            if point.y > y + height + MARGIN
                || point.y < y - MARGIN
                || point.x < x - MARGIN
                || point.x > x + CARD_WIDTH + MARGIN
            {
                return;
            }
            // Distance to the visible rectangle, not the center of a
            // partially covered card. Equal distances favor the left card.
            let dx = point.x - point.x.clamp(x, x + CARD_WIDTH);
            let dy = point.y - point.y.clamp(y, y + height);
            let distance = dx * dx + dy * dy;
            if distance < best {
                best = distance;
                closest = Some(hit);
            }
        };
        if !game.waste.is_empty() {
            consider(
                Hit::Waste,
                layout.waste_top_x(game.waste.len()),
                layout.piles_y(),
                CARD_HEIGHT,
            );
        }
        for suit in Suit::ALL {
            if !game.foundations[suit as usize].is_empty() {
                consider(
                    Hit::Foundation(suit),
                    layout.foundation_x(suit),
                    layout.piles_y(),
                    CARD_HEIGHT,
                );
            }
        }
        for (column, pile) in game.tableau.iter().enumerate() {
            let x = layout.column_x(column);
            if point.x < x - MARGIN || point.x > x + CARD_WIDTH + MARGIN {
                continue;
            }
            for (i, (y, height)) in layout.column(pile).enumerate() {
                if pile[i].face_up {
                    consider(
                        Hit::Tableau {
                            column,
                            card: Some(i),
                        },
                        x,
                        y,
                        height,
                    );
                }
            }
        }
        closest
    }

    fn turn_stock(&mut self, game: &mut Game, history: &mut History, layout: BoardLayout) {
        let drawing = !game.stock.is_empty();
        let x = if drawing {
            layout.column_x(0)
        } else {
            layout.waste_top_x(game.waste.len())
        };
        let changed = history.apply(game, Game::advance_stock);
        self.flight = (changed && (drawing || self.finishing)).then(|| Flight {
            origin: Vec2::new(x, layout.piles_y()),
            step: 0.0,
            destination: if drawing {
                Landing::Waste
            } else {
                Landing::Stock
            },
            count: 1,
            reveal: None,
            fast: self.finishing,
            started: Instant::now(),
        });
        self.selected = None;
    }

    fn fly_move(
        &mut self,
        game: &mut Game,
        history: &mut History,
        layout: BoardLayout,
        source: MoveSource,
        destination: MoveDestination,
        drop_origin: Option<Vec2>,
    ) -> bool {
        if !game.can_move(source, destination) {
            return false;
        }

        let origin = drop_origin.unwrap_or_else(|| source_origin(game, source, layout));
        let (count, step) = match source {
            MoveSource::Tableau { column, first_card } => {
                let pile = &game.tableau[column];
                // A dragged run uses the preview spacing even in compressed columns.
                let step = if drop_origin.is_some() {
                    layout.revealed_step()
                } else {
                    layout
                        .column(pile)
                        .nth(first_card)
                        .expect("validated source")
                        .1
                };
                (pile.len() - first_card, step)
            }
            _ => (1, 0.0),
        };
        let reveal = match source {
            MoveSource::Tableau { column, first_card }
                if first_card > 0 && !game.tableau[column][first_card - 1].face_up =>
            {
                Some(column)
            }
            _ => None,
        };
        if !history.apply(game, |game| game.move_cards(source, destination)) {
            return false;
        }
        self.flight = Some(Flight {
            origin,
            step,
            destination: Landing::Pile(destination),
            reveal,
            fast: self.finishing,
            count,
            started: Instant::now(),
        });
        self.selected = None;
        true
    }

    fn begin_drag(&mut self, start: Press, point: Vec2, game: &Game, layout: BoardLayout) {
        if self.drag.is_none()
            && start.moved(point)
            && let Some(source) = start.hit.and_then(|hit| hit.source(game))
        {
            self.selected = None;
            self.hint = None;
            self.no_hint = false;
            self.drag = Some(Drag {
                source,
                offset: start.point - source_origin(game, source, layout),
            });
        }
    }

    fn release(
        &mut self,
        start: Press,
        point: Vec2,
        game: &mut Game,
        layout: BoardLayout,
        history: &mut History,
        last_click: &mut Option<CardClick>,
    ) {
        let previous_click = last_click.take();
        if let Some(button @ (Hit::Control(_) | Hit::Restart(_) | Hit::Finish | Hit::Stock)) =
            start.hit
        {
            if self
                .button_at(game, point, layout, start.touch)
                .is_some_and(|(hit, _)| hit == button)
            {
                self.click(Some(button), game, history, layout);
            }
            return;
        }
        // Small finger movements can cross into the next exposed card.
        let hit = if start.touch && self.drag.is_none() && !start.moved(point) {
            start.hit
        } else {
            self.hit(game, point, layout)
        };
        if let Some(drag) = self.drag.take() {
            let moved = drag
                .drop_target(point, game, layout)
                .or_else(|| hit.and_then(Hit::destination))
                .is_some_and(|destination| {
                    self.fly_move(
                        game,
                        history,
                        layout,
                        drag.source,
                        destination,
                        Some(point - drag.offset),
                    )
                });
            if !moved {
                self.flight = Some(drag.return_flight(point, game, layout));
            }
        } else if hit == start.hit && !start.moved(point) {
            let source = hit.and_then(|hit| hit.source(game));
            let now = Instant::now();
            if let Some(source) = source
                && previous_click.is_some_and(|previous| {
                    previous.source == source
                        && now.duration_since(previous.at) <= DOUBLE_CLICK_INTERVAL
                })
            {
                if let Some(destination) = game.automatic_destination(source) {
                    self.fly_move(game, history, layout, source, destination, None);
                }
                return;
            }

            let before = history.moves();
            self.click(hit, game, history, layout);
            if history.moves() == before {
                *last_click = source.map(|source| CardClick { source, at: now });
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Flight {
    pub(super) origin: Vec2,
    pub(super) step: f32,
    pub(super) destination: Landing,
    pub(super) count: usize,
    pub(super) reveal: Option<usize>,
    fast: bool,
    started: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    Stock,
    Waste,
    ReturnWaste,
    Pile(MoveDestination),
}

impl Flight {
    pub(super) fn progress(self) -> f32 {
        let duration = match self.destination {
            Landing::Stock | Landing::Waste => DRAW_DURATION,
            Landing::Pile(_) | Landing::ReturnWaste => FLIGHT_DURATION,
        };
        let speed = if self.fast { 3.0 } else { 1.0 };
        (speed * self.started.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.0)
    }

    pub(super) fn cards_landing_on(self, destination: MoveDestination) -> usize {
        if self.destination == Landing::Pile(destination) {
            self.count
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Drag {
    pub(super) source: MoveSource,
    offset: Vec2,
}

#[derive(Component)]
pub(super) struct DragPreview;

impl Drag {
    // Returning cards are already in their original piles in the model.
    fn return_flight(self, point: Vec2, game: &Game, layout: BoardLayout) -> Flight {
        let (destination, count) = match self.source {
            MoveSource::Waste => (Landing::ReturnWaste, 1),
            MoveSource::Foundation(suit) => (Landing::Pile(MoveDestination::Foundation(suit)), 1),
            MoveSource::Tableau { column, first_card } => (
                Landing::Pile(MoveDestination::Tableau(column)),
                game.tableau[column].len() - first_card,
            ),
        };
        Flight {
            origin: point - self.offset,
            step: layout.revealed_step(),
            destination,
            count,
            reveal: None,
            fast: false,
            started: Instant::now(),
        }
    }
    fn drop_target(
        self,
        pointer: Vec2,
        game: &Game,
        layout: BoardLayout,
    ) -> Option<MoveDestination> {
        // The leading card of a dragged sequence is the one that joins the pile.
        // All cards and slots have the same size, so distances between origins
        // are also distances between centers.
        let origin = pointer - self.offset;
        let mut closest = None;
        let mut best = f32::INFINITY;
        let mut consider = |destination, target: Vec2| {
            let delta = (target - origin).abs();
            if delta.x < CARD_WIDTH
                && delta.y < CARD_HEIGHT
                && delta.length_squared() < best
                && game.can_move(self.source, destination)
            {
                best = delta.length_squared();
                closest = Some(destination);
            }
        };
        for (column, pile) in game.tableau.iter().enumerate() {
            let x = layout.column_x(column);
            if (origin.x - x).abs() >= CARD_WIDTH {
                continue;
            }
            let y = layout
                .column(pile)
                .last()
                .map_or(layout.tableau_y(), |(y, _)| y);
            consider(MoveDestination::Tableau(column), Vec2::new(x, y));
        }
        for suit in BoardLayout::FOUNDATIONS {
            consider(
                MoveDestination::Foundation(suit),
                Vec2::new(layout.foundation_x(suit), layout.piles_y()),
            );
        }
        closest
    }
}

#[derive(Clone, Copy)]
struct Press {
    touch: bool,
    hit: Option<Hit>,
    point: Vec2,
}

impl Press {
    fn moved(self, point: Vec2) -> bool {
        let limit = if self.touch {
            TOUCH_DRAG_THRESHOLD
        } else {
            MOUSE_DRAG_THRESHOLD
        };
        point.distance_squared(self.point) >= limit * limit
    }
}

struct CardClick {
    source: MoveSource,
    at: Instant,
}

// Motion is independent of selection and pile contents. A new coordinate
// must not invalidate the board's visual state.
#[derive(Default, Resource)]
pub(super) struct Pointer {
    pub(super) pressed_button: Option<Rect>,
    touch_point: Option<Vec2>,
    cursor: Option<Vec2>,
    finger: Option<u64>,
    press: Option<Press>,
    last_click: Option<CardClick>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Finish,
    Control(Control),
    Restart(RestartChoice),
    Stock,
    Waste,
    Foundation(Suit),
    Tableau { column: usize, card: Option<usize> },
}

impl Hit {
    fn source(self, game: &Game) -> Option<MoveSource> {
        match self {
            Self::Waste if !game.waste.is_empty() => Some(MoveSource::Waste),
            Self::Foundation(suit) if !game.foundations[suit as usize].is_empty() => {
                Some(MoveSource::Foundation(suit))
            }
            Self::Tableau {
                column,
                card: Some(first_card),
            } if game.tableau[column][first_card].face_up => {
                Some(MoveSource::Tableau { column, first_card })
            }
            _ => None,
        }
    }

    fn destination(self) -> Option<MoveDestination> {
        match self {
            Self::Tableau { column, .. } => Some(MoveDestination::Tableau(column)),
            Self::Foundation(suit) => Some(MoveDestination::Foundation(suit)),
            Self::Finish | Self::Control(_) | Self::Restart(_) | Self::Stock | Self::Waste => None,
        }
    }
}

pub(super) fn update_pointer(
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    board: Single<(&ComputedNode, &UiGlobalTransform), With<Board>>,
    transition: Option<Res<super::deal::Transition>>,
    mut events: MessageReader<WindowEvent>,
    mut pointer: ResMut<Pointer>,
    mut interaction: ResMut<BoardInteraction>,
    (mut game, mut history): (ResMut<Game>, ResMut<History>),
    layout: Res<BoardLayout>,
) {
    let (window_id, window) = *window;
    let mut next = *interaction;
    if next.flight.is_some_and(|flight| flight.progress() >= 1.0) {
        next.flight = None;
    }
    if next.finishing
        || transition
            .as_deref()
            .is_some_and(|t| t.phase != super::deal::Phase::Idle)
    {
        events.clear();
        next.stock_pressed = false;
        *pointer = Pointer::default();
        interaction.set_if_neq(next);
        return;
    }
    let to_board = |position: Vec2| board_point(position * window.scale_factor(), *board);

    // Keep cursor and button events ordered even when a full drag fits in one frame.
    for event in events.read() {
        if history.gather.is_some()
            || next.finishing
            || next.flight.is_some() && matches!(event, WindowEvent::TouchInput(_))
        {
            continue;
        }
        match event {
            WindowEvent::TouchInput(e) if e.window == window_id => {
                use bevy::input::touch::TouchPhase;
                let point = to_board(e.position);
                match e.phase {
                    TouchPhase::Started if pointer.finger.is_none() => {
                        pointer.finger = Some(e.id);
                        pointer.touch_point = point;
                        pointer.press = point.map(|point| Press {
                            touch: true,
                            hit: next.touch_hit(&game, point, *layout),
                            point,
                        });
                    }
                    TouchPhase::Moved if pointer.finger == Some(e.id) => {
                        if let (Some(start), Some(p)) = (pointer.press, point) {
                            next.begin_drag(start, p, &game, *layout);
                            pointer.touch_point = Some(p);
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Canceled if pointer.finger == Some(e.id) => {
                        if e.phase == TouchPhase::Ended
                            && let (Some(start), Some(p)) = (pointer.press, point)
                        {
                            next.begin_drag(start, p, &game, *layout);
                            next.release(
                                start,
                                p,
                                &mut game,
                                *layout,
                                &mut history,
                                &mut pointer.last_click,
                            );
                        }
                        pointer.finger = None;
                        pointer.press = None;
                        if e.phase == TouchPhase::Canceled {
                            pointer.last_click = None;
                            if let (Some(drag), Some(p)) =
                                (next.drag, pointer.touch_point.or(point))
                            {
                                next.flight = Some(drag.return_flight(p, &game, *layout));
                            }
                        }
                        pointer.touch_point = None;
                        next.drag = None;
                    }
                    _ => {}
                }
            }
            WindowEvent::CursorMoved(event) if event.window == window_id => {
                pointer.cursor = Some(event.position);
                if let (Some(start), Some(point)) = (pointer.press, to_board(event.position)) {
                    next.begin_drag(start, point, &game, *layout);
                }
            }
            WindowEvent::CursorLeft(event)
                if event.window == window_id && pointer.finger.is_none() =>
            {
                if let (Some(drag), Some(p)) = (next.drag, pointer.cursor.and_then(to_board)) {
                    next.flight = Some(drag.return_flight(p, &game, *layout));
                }
                *pointer = Pointer::default();
                next.drag = None;
            }
            WindowEvent::WindowFocused(event) if event.window == window_id && !event.focused => {
                *pointer = Pointer::default();
                next.drag = None;
                next.flight = None;
                if next.prompt.is_none() {
                    next.selected = None;
                    next.hint = None;
                    next.no_hint = false;
                }
            }
            WindowEvent::WindowResized(event) if event.window == window_id => {
                *pointer = Pointer::default();
                next.drag = None;
                next.flight = None;
            }
            WindowEvent::WindowScaleFactorChanged(event) if event.window == window_id => {
                *pointer = Pointer::default();
                next.drag = None;
                next.flight = None;
            }
            WindowEvent::MouseButtonInput(event)
                if event.window == window_id
                    && event.button == MouseButton::Left
                    && next.flight.is_none() =>
            {
                let point = pointer
                    .cursor
                    .or_else(|| window.cursor_position())
                    .and_then(to_board);
                if event.state == ButtonState::Pressed {
                    pointer.press = point.map(|point| Press {
                        touch: false,
                        hit: next.hit(&game, point, *layout),
                        point,
                    });
                } else if let (Some(start), Some(point)) = (pointer.press.take(), point) {
                    next.release(
                        start,
                        point,
                        &mut game,
                        *layout,
                        &mut history,
                        &mut pointer.last_click,
                    );
                } else {
                    next.drag = None;
                    pointer.last_click = None;
                }
            }
            _ => {}
        }
    }
    if pointer.is_changed() {
        let pressed = pointer.press.and_then(|start| {
            let point = if start.touch {
                pointer.touch_point
            } else {
                pointer.cursor.and_then(to_board)
            }
            .unwrap_or(start.point);
            let (hit, bounds) = next.button_at(&game, point, *layout, start.touch)?;
            (Some(hit) == start.hit).then_some((hit, bounds))
        });
        next.stock_pressed = matches!(pressed, Some((Hit::Stock, _)));
        pointer.pressed_button = pressed.map(|(_, bounds)| bounds);
    }
    interaction.set_if_neq(next);
}

#[derive(Default)]
pub(super) struct Playback {
    worker: Option<std::thread::JoinHandle<Option<Vec<Action>>>>,
    steps: std::collections::VecDeque<Action>,
}

pub(super) fn play_finish(
    mut playback: Local<Playback>,
    mut ui: ResMut<BoardInteraction>,
    mut game: ResMut<Game>,
    mut history: ResMut<History>,
    layout: Res<BoardLayout>,
) {
    if !ui.finishing || ui.flight.is_some() {
        return;
    }
    if game.is_won() {
        ui.finishing = false;
        playback.steps.clear();
        return;
    }
    if let Some(task) = &playback.worker {
        if !task.is_finished() {
            return;
        }
        let result = playback.worker.take().unwrap().join().ok().flatten();
        let Some(plan) = result else {
            ui.finishing = false;
            return;
        };
        playback.steps = plan.into();
    }
    let Some(action) = playback.steps.pop_front() else {
        let snapshot = game.clone();
        playback.worker = std::thread::Builder::new()
            .name("solitaire-finish".into())
            .spawn(move || snapshot.shortest_finish())
            .ok();
        if playback.worker.is_none() {
            ui.finishing = false;
        }
        return;
    };
    match action {
        Action::Stock => ui.turn_stock(&mut game, &mut history, *layout),
        Action::Move(from, to) => {
            ui.fly_move(&mut game, &mut history, *layout, from, to, None);
        }
    }
    if ui.flight.is_none() {
        playback.steps.clear();
        ui.finishing = false;
    }
}

#[derive(Default)]
pub(super) struct ProgressMonitor {
    position: Option<Game>,
    search: Option<ProgressCheck>,
    warned: bool,
    pending: bool,
}

/// Draws and recycling do not change reachability. Acknowledging the
/// dialog keeps it closed until a position with real progress is reached.
pub(super) fn check_stuck(
    game: Res<Game>,
    history: Res<History>,
    mut interaction: ResMut<BoardInteraction>,
    mut monitor: Local<ProgressMonitor>,
) {
    let monitor = &mut *monitor;
    if game.is_changed() {
        monitor.pending = true;
    }
    if interaction.finishing || game.is_won() {
        *monitor = ProgressMonitor::default();
        return;
    }
    if interaction.flight.is_some() || interaction.prompt.is_some() || interaction.drag.is_some() {
        return;
    }
    if monitor.pending {
        monitor.pending = false;
        // A stock draw simply moves the boundary between these two lists.
        // Preserve an in-flight search (or its finished result) on those events.
        let unchanged = monitor.position.as_ref().is_some_and(|old| {
            old.tableau == game.tableau
                && old.foundations == game.foundations
                && old
                    .waste
                    .iter()
                    .chain(old.stock.iter().rev())
                    .eq(game.waste.iter().chain(game.stock.iter().rev()))
        });
        if !unchanged {
            monitor.position = Some(game.clone());
            // Replacing a card just taken from its foundation is not an advance.
            // Undo drops snapshots, and revealing another card starts a new baseline.
            let mut best = game.foundations.each_ref().map(Vec::len);
            let covered = game.covered_count();
            for prior in history.moves.iter().rev() {
                if prior.covered_count() != covered {
                    break;
                }
                for (height, pile) in best.iter_mut().zip(&prior.foundations) {
                    *height = (*height).max(pile.len());
                }
            }
            monitor.search = Some(ProgressCheck::new(&game, best));
        }
    }
    let Some(check) = monitor.search.as_mut() else {
        return;
    };
    let started = Instant::now();
    loop {
        match check.step() {
            Progress::Searching if started.elapsed() < Duration::from_micros(600) => continue,
            Progress::Searching => return,
            Progress::Possible => monitor.warned = false,
            Progress::Stuck if !monitor.warned => {
                monitor.warned = true;
                interaction.prompt = Some(Prompt::Stuck);
            }
            Progress::Stuck | Progress::Inconclusive => {}
        }
        monitor.search = None;
        return;
    }
}

pub(super) fn position_drag_preview(
    window: Single<&Window, With<PrimaryWindow>>,
    board: Single<(&ComputedNode, &UiGlobalTransform), With<Board>>,
    interaction: Res<BoardInteraction>,
    pointer: Res<Pointer>,
    preview: Option<Single<&mut UiTransform, With<DragPreview>>>,
) {
    if let (Some(drag), Some(point), Some(mut preview)) = (
        interaction.drag,
        pointer
            .touch_point
            .or_else(|| board_cursor(&window, *board)),
        preview,
    ) {
        let position = point - drag.offset;
        preview.set_if_neq(UiTransform::from_xy(px(position.x), px(position.y)));
    }
}

fn board_cursor(window: &Window, board: (&ComputedNode, &UiGlobalTransform)) -> Option<Vec2> {
    board_point(window.physical_cursor_position()?, board)
}

fn board_point(
    physical_cursor: Vec2,
    (node, transform): (&ComputedNode, &UiGlobalTransform),
) -> Option<Vec2> {
    let from_center = transform.try_inverse()?.transform_point2(physical_cursor);
    let from_corner = from_center + node.size() / 2.0;
    // The positions of the cards are relative to the inside of the board's border.
    Some(from_corner * node.inverse_scale_factor() - Vec2::ONE)
}

fn hit_test(game: &Game, point: Vec2, layout: BoardLayout) -> Option<Hit> {
    let won = game.is_won();
    let control = layout
        .controls(won)
        .find(|&control| layout.control(control, won).contains(point));
    if let Some(control) = control {
        return Some(Hit::Control(control));
    }
    if won {
        return None;
    }

    let piles_y = layout.piles_y();
    if game.can_finish() && layout.finish_button().contains(point) {
        return Some(Hit::Finish);
    }
    let in_top_row = (piles_y..piles_y + CARD_HEIGHT).contains(&point.y);
    if in_top_row && !game.waste.is_empty() {
        let waste_x = layout.waste_top_x(game.waste.len());
        if (waste_x..waste_x + CARD_WIDTH).contains(&point.x) {
            return Some(Hit::Waste);
        }
    }

    let column = (0..game.tableau.len()).find(|&index| {
        let x = layout.column_x(index);
        (x..x + CARD_WIDTH).contains(&point.x)
    })?;

    if in_top_row {
        return match column {
            0 => Some(Hit::Stock),
            1 | 2 => None,
            _ => Some(Hit::Foundation(BoardLayout::FOUNDATIONS[column - 3])),
        };
    }

    let pile = &game.tableau[column];
    let tableau_y = layout.tableau_y();
    if pile.is_empty() && (tableau_y..tableau_y + CARD_HEIGHT).contains(&point.y) {
        return Some(Hit::Tableau { column, card: None });
    }
    layout
        .column(pile)
        .position(|(y, height)| (y..y + height).contains(&point.y))
        .map(|card| Hit::Tableau {
            column,
            card: Some(card),
        })
}

fn source_origin(game: &Game, source: MoveSource, layout: BoardLayout) -> Vec2 {
    match source {
        MoveSource::Waste => Vec2::new(layout.waste_top_x(game.waste.len()), layout.piles_y()),
        MoveSource::Foundation(suit) => Vec2::new(layout.foundation_x(suit), layout.piles_y()),
        MoveSource::Tableau { column, first_card } => {
            let (y, _) = layout
                .column(&game.tableau[column])
                .nth(first_card)
                .expect("source was hit in the same column layout");
            Vec2::new(layout.column_x(column), y)
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{input::mouse::MouseButtonInput, window::CursorMoved};
    use paciencia::game::{Card, Rank, TableauCard};
    use rand::{SeedableRng, rngs::SmallRng};

    use super::*;

    #[test]
    fn dragging_uses_overlap_and_closest_legal_card_even_when_pointer_is_elsewhere() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.tableau = default();
        game.waste = vec![Card {
            rank: Rank::Queen,
            suit: Suit::Hearts,
        }];
        for (index, suit) in [(1, Suit::Clubs), (2, Suit::Spades), (3, Suit::Diamonds)] {
            game.tableau[index].push(TableauCard {
                card: Card {
                    rank: Rank::King,
                    suit,
                },
                face_up: true,
            });
        }
        let drag = Drag {
            source: MoveSource::Waste,
            offset: Vec2::new(2., 2.),
        };
        for viewport in [Vec2::new(390., 844.), Vec2::new(1080., 760.)] {
            let (layout, _) = BoardLayout::fit(viewport);
            let target = |x, y| drag.drop_target(Vec2::new(x, y) + drag.offset, &game, layout);
            let y = layout.tableau_y();
            let x = layout.column_x(1);
            let mid = (x + layout.column_x(2)) / 2.;
            assert_eq!(target(mid - 1., y), Some(MoveDestination::Tableau(1)));
            assert_eq!(target(mid + 1., y), Some(MoveDestination::Tableau(2)));
            assert_eq!(
                target(layout.column_x(3) - 30., y),
                Some(MoveDestination::Tableau(2))
            );
            assert_eq!(target(x - CARD_WIDTH, y), None);
            assert_eq!(target(x, y - CARD_HEIGHT), None);
            let release = Vec2::new(x - CARD_WIDTH + 1., y - CARD_HEIGHT + 1.) + drag.offset;
            for touch in [false, true] {
                let mut actual = game.clone();
                let mut history = History::default();
                let mut ui = BoardInteraction::default();
                let start = Press {
                    touch,
                    point: source_origin(&game, drag.source, layout) + drag.offset,
                    hit: Some(Hit::Waste),
                };
                ui.begin_drag(start, release, &actual, layout);
                ui.release(start, release, &mut actual, layout, &mut history, &mut None);
                let flight = ui.flight.unwrap();
                assert_eq!(flight.origin, release - drag.offset);
                assert_eq!(
                    flight.destination,
                    Landing::Pile(MoveDestination::Tableau(1))
                );
                assert_eq!(flight.count, 1);
                assert_eq!(actual.tableau[1].last().unwrap().card, game.waste[0]);
                assert!(actual.waste.is_empty());
                assert_eq!(history.moves(), 1);
            }
        }
    }

    #[test]
    fn foundation_order_matches_clicks_drags_and_returns() {
        let layout = BoardLayout::default();
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        for (i, suit) in [Suit::Spades, Suit::Hearts, Suit::Clubs, Suit::Diamonds]
            .into_iter()
            .enumerate()
        {
            let pos = Vec2::new(layout.column_x(i + 3), layout.piles_y());
            let ace = Card {
                rank: Rank::Ace,
                suit,
            };
            game.waste.push(ace);
            assert_eq!(
                hit_test(&game, pos + Vec2::splat(12.), layout),
                Some(Hit::Foundation(suit))
            );
            let drag = Drag {
                source: MoveSource::Waste,
                offset: Vec2::splat(10.),
            };
            let point = pos + drag.offset - Vec2::X * (CARD_WIDTH - 1.);
            assert_eq!(
                drag.drop_target(point, &game, layout),
                Some(MoveDestination::Foundation(suit))
            );
            assert!(game.move_cards(drag.source, MoveDestination::Foundation(suit)));
            assert_eq!(
                source_origin(&game, MoveSource::Foundation(suit), layout),
                pos
            );
        }
    }

    #[test]
    fn hint_selects_a_source_cycles_and_waits_for_the_destination() {
        use super::super::{Accent, destination_accent};
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.tableau = default();
        game.stock.clear();
        let card = |rank, suit, face_up| TableauCard {
            card: Card { rank, suit },
            face_up,
        };
        game.tableau[0] = vec![
            card(Rank::Three, Suit::Spades, false),
            card(Rank::Queen, Suit::Hearts, true),
        ];
        game.tableau[1] = vec![card(Rank::King, Suit::Clubs, true)];
        game.tableau[2] = vec![card(Rank::King, Suit::Spades, true)];
        game.waste.push(Card {
            rank: Rank::Ace,
            suit: Suit::Hearts,
        });
        let initial = game.clone();
        let mut ui = BoardInteraction::default();
        let mut history = History::default();
        let layout = BoardLayout::default();
        let button = Some(Hit::Control(Control::Hint));
        ui.click(button, &mut game, &mut history, layout);
        let source = MoveSource::Tableau {
            column: 0,
            first_card: 1,
        };
        assert_eq!(ui.active_source(), Some(source));
        assert!(destination_accent(&game, ui, MoveDestination::Tableau(1)) == Accent::Destination);
        assert!(destination_accent(&game, ui, MoveDestination::Tableau(2)) == Accent::None);
        ui.click(button, &mut game, &mut history, layout);
        assert_eq!(
            ui.hint,
            Some(Action::Move(source, MoveDestination::Tableau(2)))
        );
        assert_eq!(game, initial);
        assert_eq!(history.moves(), 0);
        let point = Vec2::new(layout.column_x(2) + 10., layout.tableau_y() + 10.);
        ui.click(
            ui.touch_hit(&game, point, layout),
            &mut game,
            &mut history,
            layout,
        );
        assert_eq!(history.moves(), 1);
        assert_eq!(game.tableau[2].len(), 2);
        assert!(game.tableau[0][0].face_up);
        assert!(ui.hint.is_none() && ui.active_source().is_none());
    }

    #[test]
    fn hint_marks_stock_for_recycling_and_drawing_without_playing_it() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.tableau = default();
        game.stock.clear();
        game.waste = vec![
            Card {
                rank: Rank::Ace,
                suit: Suit::Hearts,
            },
            Card {
                rank: Rank::Seven,
                suit: Suit::Clubs,
            },
        ];
        let mut ui = BoardInteraction::default();
        let mut history = History::default();
        let layout = BoardLayout::default();
        for i in 0..2 {
            let before = game.clone();
            ui.click(
                Some(Hit::Control(Control::Hint)),
                &mut game,
                &mut history,
                layout,
            );
            assert_eq!(ui.hint, Some(Action::Stock));
            assert!(ui.active_source().is_none());
            assert_eq!(game, before);
            assert_eq!(history.moves(), i);
            let start = Press {
                touch: true,
                hit: Some(Hit::Stock),
                point: Vec2::new(layout.column_x(0) + 5., layout.piles_y() - 20.),
            };
            let end = start.point + Vec2::new(80., CARD_HEIGHT + 40.);
            assert_eq!(ui.touch_hit(&game, start.point, layout), start.hit);
            ui.release(start, end, &mut game, layout, &mut history, &mut None);
            assert!(ui.hint.is_none());
            assert_eq!(history.moves(), i + 1);
        }
        assert_eq!(game.waste[0].rank, Rank::Ace);
    }

    #[test]
    fn moving_an_ace_back_and_forth_does_not_reset_the_warning() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(17));
        game.stock.clear();
        game.tableau = std::array::from_fn(|_| Vec::new());
        game.tableau[0].push(TableauCard {
            card: Card {
                rank: Rank::Two,
                suit: Suit::Hearts,
            },
            face_up: true,
        });
        game.foundations[0].push(Card {
            rank: Rank::Ace,
            suit: Suit::Clubs,
        });
        let mut history = History::default();
        assert!(history.apply(&mut game, |g| g.move_cards(
            MoveSource::Foundation(Suit::Clubs),
            MoveDestination::Tableau(0)
        )));
        let mut app = App::new();
        app.insert_resource(game)
            .insert_resource(history)
            .init_resource::<BoardInteraction>()
            .add_systems(Update, check_stuck);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<BoardInteraction>().prompt,
            Some(Prompt::Stuck)
        );
        app.world_mut().resource_mut::<BoardInteraction>().prompt = None;
        assert!(app.world_mut().resource_mut::<Game>().move_cards(
            MoveSource::Tableau {
                column: 0,
                first_card: 1
            },
            MoveDestination::Foundation(Suit::Clubs)
        ));
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(app.world().resource::<BoardInteraction>().prompt, None);
    }
    #[test]
    fn touch_prefers_the_nearest_visible_card_and_respects_the_margin() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        for pile in &mut game.tableau {
            pile.drain(..pile.len() - 1);
        }
        let ui = BoardInteraction::default();
        for viewport in [Vec2::new(360.0, 780.0), Vec2::new(1080.0, 760.0)] {
            let (layout, _) = BoardLayout::fit(viewport);
            let x = layout.column_x(0);
            let y = layout.tableau_y();
            let left = Hit::Tableau {
                column: 0,
                card: Some(0),
            };
            let right = Hit::Tableau {
                column: 1,
                card: Some(0),
            };
            let at = |x, y| ui.touch_hit(&game, Vec2::new(x, y), layout);
            let midpoint = (x + CARD_WIDTH + layout.column_x(1)) / 2.0;
            assert_eq!(at(midpoint - 1.0, y + 20.0), Some(left));
            assert_eq!(at(midpoint + 1.0, y + 20.0), Some(right));
            assert_eq!(at(midpoint, y + 20.0), Some(left));
            assert_eq!(at(layout.column_x(1), y + 20.0), Some(right));
            let margin = CARD_WIDTH * 0.20;
            assert_eq!(at(x + 50.0, y - margin), Some(left));
            assert_eq!(at(x + 50.0, y - margin - 0.1), None);
            assert_eq!(at(x - margin, y + 5.0), Some(left));
            assert_eq!(at(x - margin - 0.1, y + 5.0), None);
            let bottom = y + CARD_HEIGHT;
            assert_eq!(at(x + 50.0, bottom + 1.0), Some(left));
            assert_eq!(at(x + 50.0, bottom + margin), Some(left));
            assert_eq!(at(x + 50.0, bottom + margin + 0.1), None);
            assert_eq!(at(midpoint - 1.0, bottom + 5.0), Some(left));
            assert_eq!(at(midpoint + 1.0, bottom + 5.0), Some(right));
            assert_eq!(
                ui.hit(&game, Vec2::new(x + 50.0, bottom + 1.0), layout),
                None
            );
            assert_eq!(ui.hit(&game, Vec2::new(midpoint, y + 20.0), layout), None);
            let point = Vec2::new(midpoint + 1.0, bottom + 5.0);
            let mut tap = ui;
            let press = Press {
                touch: true,
                hit: tap.touch_hit(&game, point, layout),
                point,
            };
            tap.release(
                press,
                point,
                &mut game,
                layout,
                &mut History::default(),
                &mut None,
            );
            assert_eq!(tap.active_source(), right.source(&game));
        }
    }

    #[test]
    fn touch_uses_exposed_strips_and_does_not_override_controls() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let (layout, _) = BoardLayout::fit(Vec2::new(360.0, 780.0));
        let ui = BoardInteraction::default();
        let x = layout.column_x(1) + 20.0;
        let y = layout.column(&game.tableau[1]).nth(1).unwrap().0;
        let point = Vec2::new(x, y - 5.0);
        assert_eq!(
            ui.touch_hit(&game, point, layout),
            Some(Hit::Tableau {
                column: 1,
                card: Some(1)
            })
        );
        game.tableau[1][0].face_up = true;
        let y = layout.column(&game.tableau[1]).nth(1).unwrap().0;
        assert_eq!(
            ui.touch_hit(&game, Vec2::new(x, y - 1.0), layout),
            Some(Hit::Tableau {
                column: 1,
                card: Some(0)
            })
        );
        game.advance_stock();
        assert_eq!(
            ui.touch_hit(&game, Vec2::new(x, layout.piles_y() - 10.0), layout),
            Some(Hit::Waste)
        );
        assert_eq!(
            ui.touch_hit(
                &game,
                Vec2::new(
                    layout.column_x(0) + CARD_WIDTH - 1.0,
                    layout.piles_y() + 10.0
                ),
                layout
            ),
            Some(Hit::Stock)
        );
        let dialog = BoardInteraction {
            prompt: Some(Prompt::Restart),
            ..default()
        };
        assert_eq!(
            dialog.touch_hit(&game, Vec2::new(x, layout.piles_y() - 10.0), layout),
            None
        );
    }
    #[test]
    fn stock_updates_preserve_all_tableau_cards_and_resize_repositions_them() {
        use super::super::{rebuild_board, setup_board};
        let mut app = App::new();
        let layout = BoardLayout::default();
        app.init_resource::<Assets<Font>>()
            .init_resource::<BoardInteraction>()
            .init_resource::<History>()
            .insert_resource(Game::deal(&mut SmallRng::seed_from_u64(42)))
            .insert_resource(layout)
            .add_systems(Startup, setup_board)
            .add_systems(Update, rebuild_board);
        app.update();
        let world = app.world_mut();
        let mut nodes = world.query::<(Entity, &Node)>();
        let tableau = |node: &Node, layout: BoardLayout| {
            node.width == px(CARD_WIDTH)
                && node.height == px(CARD_HEIGHT)
                && matches!(node.top, Val::Px(y) if y >= layout.tableau_y())
        };
        let original: Vec<_> = nodes
            .iter(world)
            .filter(|(_, node)| tableau(node, layout))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(original.len(), 28);
        for _ in 0..25 {
            assert!(app.world_mut().resource_mut::<Game>().advance_stock());
            app.update();
            assert!(
                original
                    .iter()
                    .all(|&id| app.world().get::<Node>(id).is_some())
            );
        }
        let (portrait, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        app.insert_resource(portrait);
        app.update();
        assert_eq!(
            nodes
                .iter(app.world())
                .filter(|(_, node)| tableau(node, portrait))
                .count(),
            28
        );
        assert!(
            original
                .iter()
                .all(|&id| app.world().get::<Node>(id).is_none())
        );
    }
    #[test]
    fn resizing_switches_controls_and_hit_targets_during_the_same_game() {
        use super::super::{fit_board, rebuild_board, setup_board};
        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .init_resource::<BoardInteraction>()
            .init_resource::<History>()
            .init_resource::<BoardLayout>()
            .init_resource::<UiScale>()
            .insert_resource(game.clone())
            .add_systems(Startup, setup_board)
            .add_systems(Update, (fit_board, rebuild_board).chain());
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let mut texts = app.world_mut().query::<(&Text, &ChildOf)>();
        for (width, height, bar) in [
            (1080., 760., false),
            (1024., 768., false),
            (844., 390., false),
            (390., 844., true),
            (1100., 600., false),
            (1080., 760., false),
        ] {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .resolution
                .set(width, height);
            app.update();
            let world = app.world();
            let layout = *world.resource::<BoardLayout>();
            assert_eq!(layout.is_portrait(), bar);
            for (control, label) in [
                (Control::NewGame, "Nova Partida"),
                (Control::Undo, "Desfazer"),
                (Control::Hint, "Dica"),
            ] {
                let bounds = layout.control(control, false);
                assert_eq!(
                    bounds.min.y > layout.tableau_y(),
                    bar && control != Control::Undo
                );
                let mut matches = texts.iter(world).filter(|(text, _)| text.0 == label);
                let (_, parent) = matches.next().unwrap();
                assert!(matches.next().is_none());
                let button = world.get::<ChildOf>(parent.parent()).unwrap().parent();
                let node = world.get::<Node>(button).unwrap();
                assert_eq!((node.left, node.top), (px(bounds.min.x), px(bounds.min.y)));
                assert_eq!(
                    hit_test(&game, bounds.center(), layout),
                    Some(Hit::Control(control))
                );
                assert_eq!(
                    BoardInteraction::default().touch_hit(&game, bounds.center(), layout),
                    Some(Hit::Control(control))
                );
            }
            assert_eq!(*world.resource::<Game>(), game);
        }
    }

    #[test]
    fn small_touch_drift_keeps_the_original_card_for_double_tap() {
        let (layout, _) = BoardLayout::fit(Vec2::new(390., 844.));
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.waste = vec![Card {
            rank: Rank::Ace,
            suit: Suit::Hearts,
        }];
        let point = Vec2::new(layout.column_x(1) + 2., layout.piles_y() + 32.);
        let start = Press {
            point,
            hit: Some(Hit::Waste),
            touch: true,
        };
        let end = point - Vec2::X * (CARD_WIDTH * 0.099);
        let mut ui = BoardInteraction::default();
        let mut history = History::default();
        let mut last = None;
        assert!(start.moved(point + Vec2::X * (CARD_WIDTH * 0.101)));
        assert!(
            Press {
                touch: false,
                ..start
            }
            .moved(end)
        );
        assert_eq!(ui.touch_hit(&game, end, layout), Some(Hit::Stock));
        for _ in 0..2 {
            ui.begin_drag(start, end, &game, layout);
            assert!(ui.drag.is_none());
            ui.release(start, end, &mut game, layout, &mut history, &mut last);
        }
        assert_eq!(history.moves(), 1);
        assert_eq!(game.foundations[Suit::Hearts as usize].len(), 1);
    }

    #[test]
    fn button_press_tracks_exit_reentry_and_release_for_touch_and_mouse() {
        use super::super::{BACKDROP, CREAM, RULE, draw_control_button, update_button_colors};
        use bevy::input::touch::{TouchInput, TouchPhase};
        for touch in [true, false] {
            for action in [Hit::Control(Control::NewGame), Hit::Stock] {
                let stock = action == Hit::Stock;
                let layout = BoardLayout::default();
                let new_game = layout.control(Control::NewGame, false);
                let top = Vec2::new(layout.column_x(0), layout.piles_y());
                let rect = if stock {
                    Rect::from_corners(top, top + Vec2::new(CARD_WIDTH, CARD_HEIGHT))
                } else {
                    new_game
                };
                let mut app = App::new();
                app.add_message::<WindowEvent>()
                    .init_resource::<Pointer>()
                    .init_resource::<BoardInteraction>()
                    .init_resource::<History>()
                    .insert_resource(layout)
                    .insert_resource(Game::deal(&mut SmallRng::seed_from_u64(42)))
                    .add_systems(Update, (update_pointer, update_button_colors).chain());
                let window = app
                    .world_mut()
                    .spawn((Window::default(), PrimaryWindow))
                    .id();
                let size = layout.size();
                app.world_mut().spawn((
                    Board,
                    ComputedNode {
                        size,
                        inverse_scale_factor: 1.,
                        ..default()
                    },
                    UiGlobalTransform::from_translation(size / 2.),
                ));
                app.world_mut()
                    .commands()
                    .spawn(Node::default())
                    .with_children(|ui| {
                        draw_control_button(
                            ui,
                            new_game,
                            "Nova Partida",
                            &Handle::default(),
                            16.,
                            (BACKDROP, RULE, CREAM),
                        )
                    });
                let mut buttons = app
                    .world_mut()
                    .query_filtered::<&BackgroundColor, With<super::super::ButtonStyle>>();
                let mut labels = app.world_mut().query::<&TextColor>();
                let mut event = |phase, point: Vec2, pressed| {
                    let position = point + Vec2::ONE;
                    let world = app.world_mut();
                    if touch {
                        world.write_message(WindowEvent::TouchInput(TouchInput {
                            phase,
                            window,
                            position,
                            id: 1,
                            force: None,
                        }));
                    } else {
                        world.write_message(WindowEvent::CursorMoved(CursorMoved {
                            position,
                            window,
                            delta: None,
                        }));
                        if phase != TouchPhase::Moved {
                            world.write_message(WindowEvent::MouseButtonInput(MouseButtonInput {
                                window,
                                button: MouseButton::Left,
                                state: if phase == TouchPhase::Started {
                                    ButtonState::Pressed
                                } else {
                                    ButtonState::Released
                                },
                            }));
                        }
                    }
                    app.update();
                    let world = app.world();
                    assert_eq!(
                        world.resource::<BoardInteraction>().stock_pressed,
                        stock && pressed
                    );
                    let pressed = pressed && !stock;
                    assert_eq!(
                        buttons.single(world).unwrap().0,
                        if pressed { CREAM } else { BACKDROP }
                    );
                    assert_eq!(
                        labels.single(world).unwrap().0,
                        if pressed { BACKDROP } else { CREAM }
                    );
                    world.resource::<BoardInteraction>().prompt
                };
                let from = rect.min + Vec2::new(3., if touch { -28. } else { 2. });
                let to = rect.max + Vec2::new(-3., if touch { 28. } else { -2. });
                let outside = rect.center() + Vec2::Y * (rect.height() / 2. + 30.);
                event(TouchPhase::Started, outside, false);
                event(TouchPhase::Moved, to, false);
                assert_eq!(event(TouchPhase::Ended, to, false), None);
                event(TouchPhase::Started, from, true);
                assert_eq!(event(TouchPhase::Ended, outside, false), None);
                event(TouchPhase::Started, from, true);
                event(TouchPhase::Moved, outside, false);
                event(TouchPhase::Moved, to, true);
                assert_eq!(
                    event(TouchPhase::Ended, to, false),
                    (!stock).then_some(Prompt::Restart)
                );
                assert_eq!(
                    app.world().resource::<History>().moves(),
                    usize::from(stock)
                );
            }
        }
    }

    #[test]
    fn continuous_touch_keeps_board_entities_and_moves_only_the_preview() {
        use super::super::{rebuild_board, setup_board};
        use bevy::input::touch::{TouchInput, TouchPhase};

        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let (layout, scale) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut app = App::new();
        app.add_message::<WindowEvent>()
            .init_resource::<Pointer>()
            .init_resource::<Assets<Font>>()
            .init_resource::<BoardInteraction>()
            .init_resource::<History>()
            .insert_resource(game.clone())
            .insert_resource(layout)
            .add_systems(Startup, setup_board)
            .add_systems(
                Update,
                (update_pointer, rebuild_board, position_drag_preview).chain(),
            );
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.update();
        let world = app.world_mut();
        let board = world
            .query_filtered::<Entity, With<Board>>()
            .single(world)
            .unwrap();
        let size = layout.size() * scale;
        world.entity_mut(board).insert((
            ComputedNode {
                size,
                inverse_scale_factor: 1.0 / scale,
                ..default()
            },
            UiGlobalTransform::from_translation(size / 2.0),
        ));

        let origin = Vec2::new(layout.column_x(0), layout.tableau_y());
        let touch = |phase, dx| {
            WindowEvent::TouchInput(TouchInput {
                window,
                phase,
                id: 1,
                force: None,
                position: (origin + Vec2::splat(21.0) + Vec2::X * dx) * scale,
            })
        };
        app.world_mut().write_message_batch([
            touch(TouchPhase::Started, 0.0),
            touch(TouchPhase::Moved, 24.0),
        ]);
        app.update();
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<Entity, With<Node>>();
        let mut preview = world.query_filtered::<Entity, With<DragPreview>>();
        let ghost = preview.single(world).unwrap();
        let entities: Vec<_> = nodes.iter(world).collect();
        assert!(entities.len() > 52);
        let mut rebuilds = 0;
        let start = Instant::now();
        for frame in 1..=120 {
            let dx = 24.0 + frame as f32 * 2.0;
            app.world_mut().write_message(touch(TouchPhase::Moved, dx));
            app.update();
            let world = app.world();
            if preview.single(world).unwrap() != ghost {
                rebuilds += 1;
            } else {
                let transform = world.get::<UiTransform>(ghost).unwrap();
                let node = world.get::<Node>(ghost).unwrap();
                assert_eq!(node.left, px(0.0));
                assert_eq!(node.top, px(0.0));
                assert!(
                    matches!(transform.translation.x, Val::Px(x) if (x - origin.x - dx).abs() < 0.01)
                );
                assert!(
                    matches!(transform.translation.y, Val::Px(y) if (y - origin.y).abs() < 0.01)
                );
            }
        }
        eprintln!(
            "120 drag updates: {:?}, {} nodes, {} frames with replaced preview",
            start.elapsed(),
            entities.len(),
            rebuilds
        );
        assert_eq!(rebuilds, 0);
        assert_eq!(nodes.iter(app.world()).count(), entities.len());
        assert!(
            entities
                .iter()
                .all(|&e| app.world().get::<Node>(e).is_some())
        );
        app.world_mut()
            .write_message(touch(TouchPhase::Canceled, 252.0));
        app.update();
        assert!(preview.iter(app.world()).next().is_none());
        assert_eq!(app.world().resource::<Game>(), &game);
        assert_eq!(app.world().resource::<History>().moves(), 0);
    }

    #[test]
    fn stuck_prompt_preserves_play_until_a_new_game_is_chosen() {
        let blocked = Game {
            tableau: std::array::from_fn(|_| Vec::new()),
            foundations: std::array::from_fn(|_| Vec::new()),
            stock: vec![Card {
                suit: Suit::Clubs,
                rank: Rank::Ten,
            }],
            waste: Vec::new(),
        };
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut app = App::new();
        app.insert_resource(blocked.clone())
            .insert_resource(layout)
            .init_resource::<Assets<Font>>()
            .init_resource::<History>()
            .init_resource::<BoardInteraction>()
            .add_systems(Startup, super::super::setup_board)
            .add_systems(Update, (check_stuck, super::super::rebuild_board).chain());
        app.update();
        let world = app.world_mut();
        let mut labels = world.query::<&Text>();
        for label in ["Partida travada", "Continuar", "Iniciar nova partida"] {
            assert!(labels.iter(world).any(|t| t.0 == label));
        }
        let mut game = blocked.clone();
        let mut history = History::default();
        history.moves.push(blocked.clone());
        let mut ui = world.resource_mut::<BoardInteraction>();
        assert_eq!(ui.prompt, Some(Prompt::Stuck));
        let cancel = layout.restart_choice(RestartChoice::Cancel).center();
        let hit = ui.hit(&game, cancel, layout);
        ui.click(hit, &mut game, &mut history, layout);
        assert_eq!(game, blocked);
        assert_eq!(history.moves(), 1);
        assert!(ui.prompt.is_none());
        for _ in 0..3 {
            app.world_mut().resource_mut::<Game>().advance_stock();
            app.update();
            assert!(app.world().resource::<BoardInteraction>().prompt.is_none());
        }
        // A playable position re-arms the warning.
        app.world_mut().resource_mut::<Game>().stock.push(Card {
            suit: Suit::Hearts,
            rank: Rank::Ace,
        });
        app.update();
        app.insert_resource(blocked);
        app.update();
        let mut ui = app.world_mut().resource_mut::<BoardInteraction>();
        assert_eq!(ui.prompt, Some(Prompt::Stuck));
        let confirm = layout.restart_choice(RestartChoice::Confirm).center();
        let hit = ui.hit(&game, confirm, layout);
        ui.click(hit, &mut game, &mut history, layout);
        assert!(ui.prompt.is_none());
        assert_eq!(history.moves(), 0);
        assert_eq!(game.stock.len(), 24);
        assert!(!game.is_stuck());
    }
    #[test]
    fn new_game_uses_the_prepared_deal_and_refills_the_queue() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(17));
        let prepared = Game::deal(&mut SmallRng::seed_from_u64(19));
        let expected = prepared.clone();
        let task = std::thread::spawn(move || prepared);
        let start = Instant::now();
        while !task.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        let mut history = History {
            moves: vec![game.clone()],
            next: Some(task),
            gather: None,
        };
        history.control(&mut game, Control::NewGame);
        assert_eq!(game, expected);
        assert_eq!(history.moves(), 0);
        let next = history.next.take().unwrap().join().unwrap();
        assert_eq!(next.stock.len(), 24);
    }
    #[test]
    fn restarting_requires_confirmation_and_cancel_preserves_the_game_and_history() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let mut history = History::default();
        assert!(history.apply(&mut game, Game::advance_stock));
        let before = game.clone();
        let mut interaction = BoardInteraction::default();
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let new_game = layout.control(Control::NewGame, false).center();
        let stock = Vec2::new(layout.column_x(0) + 10.0, layout.piles_y() + 10.0);

        interaction.click(
            interaction.hit(&game, new_game, layout),
            &mut game,
            &mut history,
            layout,
        );
        assert_eq!(interaction.prompt, Some(Prompt::Restart));
        assert_eq!(game, before);
        assert_eq!(history.moves(), 1);
        assert_eq!(interaction.hit(&game, stock, layout), None);

        let cancel = layout.restart_choice(RestartChoice::Cancel).center();
        interaction.click(
            interaction.hit(&game, cancel, layout),
            &mut game,
            &mut history,
            layout,
        );
        assert!(interaction.prompt.is_none());
        assert_eq!(game, before);
        assert_eq!(history.moves(), 1);

        interaction.click(
            interaction.hit(&game, new_game, layout),
            &mut game,
            &mut history,
            layout,
        );
        let confirm = layout.restart_choice(RestartChoice::Confirm).center();
        interaction.click(
            interaction.hit(&game, confirm, layout),
            &mut game,
            &mut history,
            layout,
        );
        assert!(interaction.prompt.is_none());
        assert_eq!(history.moves(), 0);
        assert_eq!(game.stock.len(), 24);
        assert!(game.waste.is_empty());
    }

    #[test]
    fn drawing_flips_from_the_stock_to_the_front_of_the_waste() {
        use super::super::{FlipSide, FlyingCard, animate_cards, rebuild_board, setup_board};

        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        assert!(game.advance_stock());
        assert!(game.advance_stock());
        let expected = *game.stock.last().unwrap();
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut interaction = BoardInteraction::default();
        let mut history = History::default();
        interaction.click(Some(Hit::Stock), &mut game, &mut history, layout);
        assert_eq!(game.waste.last(), Some(&expected));
        assert_eq!(history.moves(), 1);
        assert_eq!(interaction.flight.unwrap().destination, Landing::Waste);

        let mut view = App::new();
        view.init_resource::<Assets<Font>>()
            .insert_resource(history)
            .insert_resource(interaction)
            .insert_resource(layout)
            .insert_resource(game)
            .add_systems(Startup, setup_board)
            .add_systems(Update, (rebuild_board, animate_cards).chain());
        view.world_mut()
            .resource_mut::<BoardInteraction>()
            .flight
            .as_mut()
            .unwrap()
            .started = Instant::now();
        view.update();
        let world = view.world_mut();
        let mut card = world.query::<(&FlyingCard, &UiTransform)>();
        let (route, _) = card.single(world).unwrap();
        assert_eq!(route.from, Vec2::new(layout.column_x(0), layout.piles_y()));
        assert_eq!(route.to, Vec2::new(layout.waste_top_x(3), layout.piles_y()));
        let mut sides = world.query::<(&FlipSide, &Visibility)>();
        assert_eq!(
            sides
                .iter(world)
                .filter(|(_, visible)| **visible != Visibility::Hidden)
                .map(|(side, _)| side.front)
                .collect::<Vec<_>>(),
            [false]
        );

        world
            .resource_mut::<BoardInteraction>()
            .flight
            .as_mut()
            .unwrap()
            .started = Instant::now() - DRAW_DURATION;
        view.update();
        let (_, transform) = card.single(view.world()).unwrap();
        assert_eq!(transform.translation.x, px(layout.waste_top_x(3)));
        assert_eq!(
            sides
                .iter(view.world())
                .filter(|(_, visible)| **visible != Visibility::Hidden)
                .map(|(side, _)| side.front)
                .collect::<Vec<_>>(),
            [true]
        );
    }

    #[test]
    fn only_the_front_card_of_the_waste_fan_can_be_selected() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        for _ in 0..4 {
            assert!(game.advance_stock());
        }

        for viewport in [Vec2::new(390.0, 844.0), Vec2::new(1080.0, 760.0)] {
            let (layout, _) = BoardLayout::fit(viewport);
            let y = layout.piles_y() + 10.0;
            let top_x = layout.waste_top_x(game.waste.len());
            assert_eq!(top_x, layout.waste_x(2));
            assert!(top_x + CARD_WIDTH < layout.column_x(3));
            for index in 0..2 {
                assert_eq!(
                    hit_test(&game, Vec2::new(layout.waste_x(index) + 10.0, y), layout),
                    None
                );
            }
            assert_eq!(
                hit_test(&game, Vec2::new(top_x + CARD_WIDTH - 2.0, y), layout),
                Some(Hit::Waste)
            );
            assert_eq!(source_origin(&game, MoveSource::Waste, layout).x, top_x);
        }
    }

    #[test]
    fn double_click_prefers_the_foundation_then_the_rightmost_legal_column() {
        let layout = BoardLayout::default();
        let point = Vec2::new(layout.column_x(1) + 20.0, layout.piles_y() + 20.0);
        let press = Press {
            touch: false,
            hit: Some(Hit::Waste),
            point,
        };

        for (rank, parent_rank, expected) in [
            (
                Rank::Ace,
                Rank::Two,
                MoveDestination::Foundation(Suit::Hearts),
            ),
            (Rank::Seven, Rank::Eight, MoveDestination::Tableau(5)),
            (Rank::King, Rank::Queen, MoveDestination::Tableau(4)),
        ] {
            let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
            let card = Card {
                rank,
                suit: Suit::Hearts,
            };
            game.waste = vec![card];
            game.tableau = std::array::from_fn(|_| Vec::new());
            for (column, suit) in [(1, Suit::Clubs), (5, Suit::Spades), (6, Suit::Diamonds)] {
                game.tableau[column].push(TableauCard {
                    card: Card {
                        rank: parent_rank,
                        suit,
                    },
                    face_up: true,
                });
            }
            let original = game.clone();
            let mut interaction = BoardInteraction::default();
            let mut history = History::default();
            let mut last_click = None;

            interaction.release(
                press,
                point,
                &mut game,
                layout,
                &mut history,
                &mut last_click,
            );
            assert_eq!(game, original);
            assert_eq!(interaction.active_source(), Some(MoveSource::Waste));
            interaction.release(
                press,
                point,
                &mut game,
                layout,
                &mut history,
                &mut last_click,
            );
            assert_eq!(history.moves(), 1);
            assert!(game.waste.is_empty());
            assert_eq!(interaction.active_source(), None);
            let flight = interaction.flight.unwrap();
            assert_eq!(flight.destination, Landing::Pile(expected));
            assert_eq!(
                flight.origin,
                Vec2::new(layout.waste_x(0), layout.piles_y())
            );
            match expected {
                MoveDestination::Foundation(suit) => {
                    assert_eq!(game.foundations[suit as usize], [card])
                }
                MoveDestination::Tableau(column) => {
                    assert_eq!(game.tableau[column].last().unwrap().card, card)
                }
            }
            history.control(&mut game, Control::Undo);
            assert_eq!(game, original);
        }
    }

    #[test]
    fn lifted_cards_are_drawn_once_and_only_a_valid_move_flips_the_card_below() {
        use super::super::{FlipSide, FlyingCard, animate_cards, rebuild_board, setup_board};
        let layout = BoardLayout::default();
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.tableau = default();
        game.stock.clear();
        let entry = |rank, suit, face_up| TableauCard {
            card: Card { rank, suit },
            face_up,
        };
        game.tableau[0] = vec![
            entry(Rank::Two, Suit::Clubs, false),
            entry(Rank::Queen, Suit::Hearts, true),
            entry(Rank::Jack, Suit::Clubs, true),
        ];
        game.tableau[1] = vec![entry(Rank::King, Suit::Spades, true)];
        let source = MoveSource::Tableau {
            column: 0,
            first_card: 1,
        };
        let drag = Drag {
            source,
            offset: Vec2::splat(10.),
        };
        let mut ui = BoardInteraction {
            drag: Some(drag),
            ..default()
        };
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .init_resource::<History>()
            .insert_resource(layout)
            .insert_resource(game.clone())
            .insert_resource(ui)
            .add_systems(Startup, setup_board)
            .add_systems(Update, (rebuild_board, animate_cards).chain());
        app.update();
        let mut labels = app.world_mut().query::<&Text>();
        let mut flying = app.world_mut().query::<&FlyingCard>();
        let mut sides = app.world_mut().query::<(&FlipSide, &Visibility)>();
        let count = |labels: &mut QueryState<&Text>, world: &World, label: &str| {
            labels.iter(world).filter(|text| text.0 == label).count()
        };
        assert_eq!(count(&mut labels, app.world(), "Q♥"), 1);
        assert_eq!(count(&mut labels, app.world(), "J♣"), 1);
        assert_eq!(count(&mut labels, app.world(), "2♣"), 0);
        // The empty diamond foundation also displays this glyph.
        let diamonds_before = count(&mut labels, app.world(), "♦");
        assert_eq!(diamonds_before, 2);
        ui.drag = None;
        ui.flight = Some(drag.return_flight(Vec2::splat(50.), &game, layout));
        app.insert_resource(ui);
        app.update();
        assert_eq!(flying.iter(app.world()).count(), 2);
        assert_eq!(sides.iter(app.world()).count(), 0);
        assert_eq!(count(&mut labels, app.world(), "Q♥"), 1);
        assert_eq!(count(&mut labels, app.world(), "2♣"), 0);
        ui.flight = None;
        assert!(ui.fly_move(
            &mut game,
            &mut History::default(),
            layout,
            source,
            MoveDestination::Tableau(1),
            None
        ));
        app.insert_resource(game).insert_resource(ui);
        app.update();
        assert_eq!(
            flying
                .iter(app.world())
                .filter(|f| f.flip && f.from == f.to)
                .count(),
            1
        );
        for (side, visibility) in sides.iter(app.world()) {
            assert_eq!(side.front, *visibility == Visibility::Hidden);
        }
        app.world_mut()
            .resource_mut::<BoardInteraction>()
            .flight
            .as_mut()
            .unwrap()
            .started = Instant::now() - FLIGHT_DURATION;
        app.update();
        for (side, visibility) in sides.iter(app.world()) {
            assert_eq!(side.front, *visibility != Visibility::Hidden);
        }
        app.world_mut().resource_mut::<BoardInteraction>().flight = None;
        app.update();
        assert_eq!(count(&mut labels, app.world(), "2♣"), 1);
        assert_eq!(count(&mut labels, app.world(), "♦"), diamonds_before - 1);
        assert_eq!(flying.iter(app.world()).count(), 0);
    }

    #[test]
    fn waste_drag_exposes_previous_card_and_returns_without_turning_over() {
        use super::super::{FlyingCard, rebuild_board, setup_board};
        let layout = BoardLayout::default();
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        game.tableau = default();
        game.waste = [Rank::Two, Rank::Three, Rank::Four, Rank::Five]
            .map(|rank| Card {
                rank,
                suit: Suit::Spades,
            })
            .to_vec();
        let drag = Drag {
            source: MoveSource::Waste,
            offset: Vec2::splat(10.),
        };
        let mut ui = BoardInteraction {
            drag: Some(drag),
            ..default()
        };
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .init_resource::<History>()
            .insert_resource(layout)
            .insert_resource(game.clone())
            .insert_resource(ui)
            .add_systems(Startup, setup_board)
            .add_systems(Update, rebuild_board);
        app.update();
        let mut labels = app.world_mut().query::<&Text>();
        for label in ["4♠", "5♠"] {
            assert_eq!(labels.iter(app.world()).filter(|t| t.0 == label).count(), 1);
        }
        ui.drag = None;
        ui.flight = Some(drag.return_flight(Vec2::splat(50.), &game, layout));
        app.insert_resource(ui);
        app.update();
        let route = app
            .world_mut()
            .query::<&FlyingCard>()
            .single(app.world())
            .unwrap();
        assert!(!route.flip);
        assert_eq!(route.to, source_origin(&game, drag.source, layout));
        assert_eq!(labels.iter(app.world()).filter(|t| t.0 == "5♠").count(), 1);
    }

    #[test]
    fn click_to_move_animates_each_card_in_a_sequence() {
        use super::super::{FlyingCard, animate_cards, rebuild_board, setup_board};

        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let face = |rank, suit| TableauCard {
            card: Card { rank, suit },
            face_up: true,
        };
        game.tableau[0] = vec![
            face(Rank::Queen, Suit::Hearts),
            face(Rank::Jack, Suit::Clubs),
        ];
        game.tableau[1] = vec![face(Rank::King, Suit::Spades)];
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut interaction = BoardInteraction::default();
        let mut history = History::default();
        interaction.click(
            Some(Hit::Tableau {
                column: 0,
                card: Some(0),
            }),
            &mut game,
            &mut history,
            layout,
        );
        interaction.click(
            Some(Hit::Tableau {
                column: 1,
                card: Some(0),
            }),
            &mut game,
            &mut history,
            layout,
        );
        assert_eq!(game.tableau[1].len(), 3);
        let flight = interaction.flight.as_mut().unwrap();
        assert_eq!(flight.count, 2);
        flight.started = Instant::now() - FLIGHT_DURATION / 2;

        let mut view = App::new();
        view.init_resource::<Assets<Font>>()
            .insert_resource(history)
            .insert_resource(interaction)
            .insert_resource(layout)
            .insert_resource(game)
            .add_systems(Startup, setup_board)
            .add_systems(Update, (rebuild_board, animate_cards).chain());
        view.update();
        let world = view.world_mut();
        let mut cards = world.query::<(&FlyingCard, &UiTransform)>();
        let mut routes: Vec<_> = cards
            .iter(world)
            .map(|(card, transform)| {
                assert!(matches!(transform.translation.x, Val::Px(x) if x > card.from.x && x <= card.to.x));
                (card.from.y, card.to.y)
            })
            .collect();
        routes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let step = layout.revealed_step();
        let y = layout.tableau_y();
        assert_eq!(routes, [(y, y + step), (y + step, y + 2.0 * step)]);
        world.resource_mut::<BoardInteraction>().flight = None;
        view.update();
        assert_eq!(cards.iter(view.world()).count(), 0);
    }

    #[test]
    fn hits_the_visible_strip_and_the_card_in_front_separately() {
        let game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let layout = BoardLayout::default();
        let x = layout.column_x(1) + CARD_WIDTH / 2.0;
        let mut column = layout.column(&game.tableau[1]);
        let (covered_y, covered_height) = column.next().unwrap();
        let (face_y, _) = column.next().unwrap();
        let covered = hit_test(
            &game,
            Vec2::new(x, covered_y + covered_height / 2.0),
            layout,
        )
        .unwrap();
        let face = hit_test(&game, Vec2::new(x, face_y + 1.0), layout).unwrap();

        assert_eq!(covered.source(&game), None);
        assert_eq!(
            face.source(&game),
            Some(MoveSource::Tableau {
                column: 1,
                first_card: 1
            })
        );
        assert_eq!(covered.destination(), face.destination());
    }

    #[test]
    fn clicks_draw_select_and_move_a_card_to_an_empty_foundation() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let ace = Card {
            rank: Rank::Ace,
            suit: Suit::Hearts,
        };
        game.stock = vec![ace];
        game.tableau = std::array::from_fn(|_| Vec::<TableauCard>::new());
        let mut interaction = BoardInteraction::default();
        let mut history = History::default();
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let y = layout.piles_y() + 10.0;
        let initial = game.clone();

        let stock = hit_test(&game, Vec2::new(layout.column_x(0) + 10.0, y), layout);
        interaction.click(stock, &mut game, &mut history, layout);
        assert_eq!(game.waste, [ace]);
        let drawn = game.clone();
        interaction.click(stock, &mut game, &mut history, layout);
        assert_eq!(game.stock, [ace]);
        assert!(game.waste.is_empty());
        let undo = Some(Hit::Control(Control::Undo));
        interaction.click(undo, &mut game, &mut history, layout);
        assert_eq!(game, drawn);
        interaction.click(undo, &mut game, &mut history, layout);
        assert_eq!(game, initial);
        assert_eq!(history.moves(), 0);
        interaction.click(stock, &mut game, &mut history, layout);
        assert_eq!(game.waste, [ace]);

        let waste = hit_test(&game, Vec2::new(layout.column_x(1) + 10.0, y), layout);
        interaction.click(waste, &mut game, &mut history, layout);
        assert_eq!(interaction.active_source(), Some(MoveSource::Waste));

        let foundation = hit_test(
            &game,
            Vec2::new(layout.foundation_x(Suit::Hearts) + 10.0, y),
            layout,
        );
        interaction.click(foundation, &mut game, &mut history, layout);
        assert_eq!(game.foundations[Suit::Hearts as usize], [ace]);
        assert!(game.waste.is_empty());
        assert_eq!(interaction.active_source(), None);
        assert_eq!(history.moves(), 2);
    }

    #[test]
    fn preserves_fast_drag_order_on_a_scaled_board() {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        let hearts = |rank| Card {
            rank,
            suit: Suit::Hearts,
        };
        let clubs = |rank| Card {
            rank,
            suit: Suit::Clubs,
        };
        let face = |card| TableauCard {
            card,
            face_up: true,
        };
        game.tableau[0] = vec![
            TableauCard {
                card: clubs(Rank::Two),
                face_up: false,
            },
            face(clubs(Rank::King)),
            face(hearts(Rank::Queen)),
        ];
        game.tableau[1] = vec![face(hearts(Rank::Jack))];
        game.tableau[2].clear();
        let original = game.clone();

        let (layout, scale) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut app = App::new();
        app.add_message::<WindowEvent>()
            .init_resource::<Pointer>()
            .init_resource::<BoardInteraction>()
            .init_resource::<History>()
            .insert_resource(game)
            .insert_resource(layout)
            .add_systems(Update, update_pointer);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let corner = Vec2::splat(20.0);
        let size = layout.size() * scale;
        app.world_mut().spawn((
            Board,
            ComputedNode {
                size,
                inverse_scale_factor: 1.0 / scale,
                ..default()
            },
            UiGlobalTransform::from_translation(corner + size / 2.0),
        ));
        let cursor = |column| CursorMoved {
            window,
            position: corner
                + (Vec2::new(
                    layout.column_x(column) + 10.0,
                    if column == 0 {
                        layout.column(&original.tableau[0]).nth(1).unwrap().0 + 10.0
                    } else {
                        layout.tableau_y() + 10.0
                    },
                ) + Vec2::ONE)
                    * scale,
            delta: None,
        };
        let button = |state| MouseButtonInput {
            window,
            button: MouseButton::Left,
            state,
        };

        for destination in [1, 2] {
            let events: [WindowEvent; 4] = [
                cursor(0).into(),
                button(ButtonState::Pressed).into(),
                cursor(destination).into(),
                button(ButtonState::Released).into(),
            ];
            app.world_mut().write_message_batch(events);
            app.update();
            let game = app.world().resource::<Game>();
            if destination == 1 {
                assert_eq!(game, &original);
                assert_eq!(app.world().resource::<History>().moves(), 0);
                let mut ui = app.world_mut().resource_mut::<BoardInteraction>();
                let flight = ui.flight.as_mut().unwrap();
                assert_eq!(
                    flight.destination,
                    Landing::Pile(MoveDestination::Tableau(0))
                );
                assert_eq!(flight.count, 2);
                assert_eq!(flight.reveal, None);
                flight.started = Instant::now() - FLIGHT_DURATION;
            } else {
                assert!(game.tableau[0][0].face_up);
                assert_eq!(game.tableau[2], original.tableau[0][1..]);
                assert_eq!(app.world().resource::<History>().moves(), 1);
            }
            assert_eq!(
                app.world().resource::<BoardInteraction>().active_source(),
                None
            );
        }

        // Finish the landing before sending the next input.
        {
            let mut ui = app.world_mut().resource_mut::<BoardInteraction>();
            let flight = ui.flight.as_mut().unwrap();
            assert_eq!(flight.count, 2);
            assert_eq!(flight.step, layout.revealed_step());
            assert_eq!(flight.reveal, Some(0));
            assert_eq!(
                flight.destination,
                Landing::Pile(MoveDestination::Tableau(2))
            );
            flight.started = Instant::now() - FLIGHT_DURATION;
        }
        let undo = CursorMoved {
            position: corner + (layout.control(Control::Undo, false).center() + Vec2::ONE) * scale,
            ..cursor(0)
        };
        let events: [WindowEvent; 3] = [
            undo.into(),
            button(ButtonState::Pressed).into(),
            button(ButtonState::Released).into(),
        ];
        app.world_mut().write_message_batch(events);
        app.update();
        assert_eq!(app.world().resource::<Game>(), &original);
        assert_eq!(app.world().resource::<History>().moves(), 0);
        // Repeat the drag by touch after undoing the mouse move.
        use bevy::input::touch::{TouchInput, TouchPhase};
        let touch = |phase, column| {
            WindowEvent::TouchInput(TouchInput {
                window,
                phase,
                position: cursor(column).position,
                id: 1,
                force: None,
            })
        };
        for phase in [TouchPhase::Canceled, TouchPhase::Ended] {
            app.world_mut().write_message_batch([
                touch(TouchPhase::Started, 0),
                touch(TouchPhase::Moved, 2),
                touch(phase, 2),
            ]);
            app.update();
            let game = app.world().resource::<Game>();
            if phase == TouchPhase::Canceled {
                assert_eq!(game, &original);
                let mut ui = app.world_mut().resource_mut::<BoardInteraction>();
                let flight = ui.flight.as_mut().unwrap();
                assert_eq!(flight.reveal, None);
                flight.started = Instant::now() - FLIGHT_DURATION;
            } else {
                assert_eq!(game.tableau[2], original.tableau[0][1..]);
            }
            assert!(app.world().resource::<BoardInteraction>().drag.is_none());
        }
    }

    fn complete_game() -> Game {
        let mut game = Game::deal(&mut SmallRng::seed_from_u64(42));
        for card in game.stock.drain(..).chain(
            game.tableau
                .iter_mut()
                .flat_map(|pile| pile.drain(..).map(|entry| entry.card)),
        ) {
            game.foundations[card.suit as usize].push(card);
        }
        for pile in &mut game.foundations {
            pile.sort_by_key(|card| card.rank as u8);
        }
        game
    }

    #[test]
    fn finish_button_recycles_animates_and_counts_each_step() {
        use super::super::{animate_cards, rebuild_board, setup_board};
        let mut game = complete_game();
        let king = game.foundations[0].pop().unwrap();
        game.tableau[0].push(TableauCard {
            card: king,
            face_up: true,
        });
        game.waste = game.foundations[0].split_off(10); // J under Q, no red king on the board
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let mut ui = BoardInteraction::default();
        let button = layout.finish_button().center();
        game.tableau[0][0].face_up = false;
        assert_ne!(ui.hit(&game, button, layout), Some(Hit::Finish));
        game.tableau[0][0].face_up = true;
        let hit = ui.hit(&game, button, layout);
        assert_eq!(hit, Some(Hit::Finish));
        let mut history = History::default();
        ui.click(hit, &mut game, &mut history, layout);
        assert!(ui.finishing);
        let mut app = App::new();
        app.init_resource::<Assets<Font>>()
            .insert_resource(history)
            .insert_resource(ui)
            .insert_resource(game)
            .insert_resource(layout)
            .add_systems(Startup, setup_board)
            .add_systems(Update, (play_finish, rebuild_board, animate_cards).chain());
        let start = Instant::now();
        for (index, expected) in [
            Landing::Stock,
            Landing::Waste,
            Landing::Pile(MoveDestination::Foundation(Suit::Clubs)),
            Landing::Waste,
            Landing::Pile(MoveDestination::Foundation(Suit::Clubs)),
            Landing::Pile(MoveDestination::Foundation(Suit::Clubs)),
        ]
        .into_iter()
        .enumerate()
        {
            loop {
                app.update();
                if app.world().resource::<BoardInteraction>().flight.is_some() {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            let world = app.world_mut();
            assert_eq!(world.resource::<History>().moves(), index + 1);
            let mut labels = world.query::<&Text>();
            assert!(
                labels
                    .iter(world)
                    .any(|text| text.0 == format!("Jogadas · {}", index + 1))
            );
            let mut interaction = world.resource_mut::<BoardInteraction>();
            let flight = interaction.flight.unwrap();
            assert!(flight.fast);
            assert_eq!(flight.destination, expected);
            interaction.flight = None;
        }
        app.update();
        assert!(app.world().resource::<Game>().is_won());
        assert!(!app.world().resource::<BoardInteraction>().finishing);
    }

    #[test]
    fn park_a_king_instead_of_recycling_the_entire_waste() {
        let mut game = complete_game();
        game.waste = game.foundations[0].split_off(11);
        let plan = game.shortest_finish().unwrap();
        assert_eq!(plan.len(), 3);
        assert!(matches!(
            plan[0],
            Action::Move(MoveSource::Waste, MoveDestination::Tableau(_))
        ));
        for action in plan {
            assert!(action.apply(&mut game));
        }
        assert!(game.is_won());
    }

    #[test]
    fn victory_shows_replay_and_allows_undoing_the_last_card() {
        let mut game = complete_game();
        game.waste
            .push(game.foundations[Suit::Spades as usize].pop().unwrap());
        let before_win = game.clone();
        let mut interaction = BoardInteraction::default();
        let mut history = History::default();
        let (layout, _) = BoardLayout::fit(Vec2::new(390.0, 844.0));
        let final_move =
            |interaction: &mut BoardInteraction, game: &mut Game, history: &mut History| {
                interaction.click(Some(Hit::Waste), game, history, layout);
                interaction.click(Some(Hit::Foundation(Suit::Spades)), game, history, layout);
            };
        let control_hit = |game: &Game, control| {
            hit_test(
                game,
                layout.control(control, game.is_won()).center(),
                layout,
            )
        };

        final_move(&mut interaction, &mut game, &mut history);
        assert!(game.is_won());
        assert_eq!(history.moves(), 1);
        assert_eq!(
            hit_test(
                &game,
                Vec2::new(layout.column_x(0) + 10.0, layout.piles_y() + 10.0),
                layout
            ),
            None
        );

        let mut view = App::new();
        view.init_resource::<Assets<Font>>()
            .init_resource::<BoardInteraction>()
            .insert_resource(layout)
            .insert_resource(game.clone())
            .insert_resource(std::mem::take(&mut history))
            .add_systems(Startup, super::super::setup_board)
            .add_systems(Update, super::super::rebuild_board);
        view.update();
        let world = view.world_mut();
        let mut labels = world.query::<&Text>();
        assert!(labels.iter(world).any(|text| text.0 == "Você venceu!"));
        assert!(labels.iter(world).any(|text| text.0 == "Jogar novamente"));
        history = world.remove_resource::<History>().unwrap();

        interaction.click(
            control_hit(&game, Control::Undo),
            &mut game,
            &mut history,
            layout,
        );
        assert_eq!(game, before_win);
        assert_eq!(history.moves(), 0);

        final_move(&mut interaction, &mut game, &mut history);
        interaction.click(
            control_hit(&game, Control::NewGame),
            &mut game,
            &mut history,
            layout,
        );
        assert!(!game.is_won());
        assert_eq!(history.moves(), 0);
        assert_eq!(game.stock.len(), 24);
        assert_eq!(game.tableau.each_ref().map(Vec::len), [1, 2, 3, 4, 5, 6, 7]);
        let new_game = game.clone();
        interaction.click(
            control_hit(&game, Control::Undo),
            &mut game,
            &mut history,
            layout,
        );
        assert_eq!(game, new_game);
    }
}
