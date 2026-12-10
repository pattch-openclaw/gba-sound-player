//! The surface's host gate (2a PR-(3), §5.2/§5.3/§10.2).
//!
//! Everything here reads the **platform-free** half of `chrome.rs` and `surface.rs`: the authored
//! tiles, the map writes a frame produces, and the geometry those writes land on. That is the part
//! that decides what the screen says, so it is the part a gate can hold. The agb half (two
//! backgrounds, one commit) is compiled by `make album-rom` and judged by a human looking at the
//! screen — §5.6's own rule is that the legibility witness is a person, not a snapshot.
//!
//! What this file deliberately does **not** do: compare any pixels against any renderer. §5.5a's
//! argument applies here too — a second renderer that agreed with the first would prove the two
//! implementations match, not that either is right. The legs below assert *geometry* (which cells,
//! which tiles, how many), and AP-4/AP-7a own art and hardware.

use album_player::nodiv;
use album_player::ui::scene::list;
use album_player::{chrome, geometry, glyphs, layout, surface};

/// A 30×20 picture built by applying batches of writes in layer order, the way the three
/// backgrounds plus a frame compose on the device. `None` is an untouched cell; the layered apply
/// (`apply_stacked`) skips the text layer's transparent page fill so the band art beneath it shows,
/// which is the composition the ROM now performs.
struct Canvas {
    grid: Vec<Vec<Option<surface::Write>>>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            grid: vec![vec![None; layout::SCREEN_COLS as usize]; layout::SCREEN_ROWS as usize],
        }
    }

    /// Apply a layer whose cells are all visible (the scene's blank and the chrome/title bands).
    fn apply(&mut self, writes: &surface::Writes) {
        for w in writes.as_slice() {
            self.grid[w.y as usize][w.x as usize] = Some(*w);
        }
    }

    /// Apply the foreground layer, leaving the cell beneath in place where the foreground writes the
    /// transparent page tile. This is why the chrome fill still shows through the clock's padding.
    fn apply_stacked(&mut self, writes: &surface::Writes) {
        for w in writes.as_slice() {
            // Only the *chrome* page tile is transparent; a glyph tile 0 is a different tileset.
            if w.source == surface::Source::Chrome && w.tile == chrome::FILL_PAGE {
                continue;
            }
            self.grid[w.y as usize][w.x as usize] = Some(*w);
        }
    }

    fn row(&self, y: u32) -> String {
        self.grid[y as usize]
            .iter()
            .map(|c| tile_char(c.as_ref()))
            .collect()
    }

    fn print(&self, label: &str) {
        println!("--- {label} ---");
        for (y, row) in self.grid.iter().enumerate() {
            let line: String = row.iter().map(|c| tile_char(c.as_ref())).collect();
            println!("{y:02}|{line}|");
        }
    }
}

/// One character per cell, chosen so the bands, the icons, the bar and the glyphs are all
/// distinguishable at a glance. **The source is checked first**: a glyph and a chrome tile share one
/// 10-bit index space, so reading the tile number alone garbles any glyph whose atlas index falls in
/// the chrome range — which the early punctuation glyphs do. The picture must name the tileset the
/// write names, not guess by index.
fn tile_char(cell: Option<&surface::Write>) -> char {
    let Some(w) = cell else {
        return '.';
    };
    if w.tile == 0xFFFF {
        return '.';
    }
    match w.source {
        surface::Source::Glyph => glyph_char(w.tile),
        surface::Source::Art => 'A',
        surface::Source::Viz => 'v',
        surface::Source::Chrome => match w.tile {
            chrome::FILL_PAGE => ' ',
            chrome::FILL_SCENE => '_',
            chrome::FILL_CHROME => '=',
            chrome::FILL_TITLE => '-',
            // Every cell of an item's 2x2 box names its drawing (CHROME-ART-3): the drawing whose
            // run of `ICON_TILES_EACH` tiles the cell's tile falls in.
            t if (chrome::ICON_PLAY..chrome::BAR_FIRST).contains(&t) => {
                match t - (t - chrome::ICON_PLAY) % chrome::ICON_TILES_EACH as u16 {
                    chrome::ICON_PLAY => 'P',
                    // The pause drawing is two bars; 'B' is the mnemonic the composite gives it, and
                    // the boot frame's assertion reads it as "audio is running" by that character.
                    chrome::ICON_PAUSE => 'B',
                    chrome::ICON_PREV => '<',
                    chrome::ICON_NEXT => '>',
                    _ => '?',
                }
            }
            t if (chrome::BAR_FIRST..chrome::BAR_FIRST + chrome::BAR_TILES as u16).contains(&t) => {
                match t - chrome::BAR_FIRST {
                    0 => ':',
                    8 => '#',
                    _ => '|',
                }
            }
            _ => '?',
        },
    }
}

/// The character a glyph tile draws, recovered from the atlas's own slot table, so the composite is
/// checkable against the string the surface was given rather than against a copy of it.
fn glyph_char(tile: u16) -> char {
    if tile == glyphs::BLANK_TILE {
        return '.';
    }
    for code in 0x20u32..=0x7e {
        let c = char::from_u32(code).unwrap();
        if let Some(slot) = glyphs::slot(c) {
            if slot.tile0 == glyphs::BLANK_TILE {
                continue;
            }
            // Both rows of a glyph answer the character, so a line renders as the same text on its
            // two tile rows — which is what a 16 px line box over an 8 px cell looks like, and what
            // makes "the bottom half went missing" a visible difference rather than an assumed one.
            let rows = glyphs::TILE_ROWS_PER_LINE as u16;
            if tile >= slot.tile0 && tile < slot.tile0 + rows {
                return c;
            }
        }
    }
    '?'
}

/// A view whose debug word names its transport state.
///
/// `focus` is `None` here — R8's zero state, which is what every leg below is about and what the
/// shell passes until UI-1d (ALBUM-UI.md §9). The caret's own leg sets the field on the value it
/// builds rather than widening this helper, because six positional booleans-and-strings is how a
/// call site stops reading as the frame it draws.
///
/// `paused` is derived from the word here so every call site below reads as the state it means. The
/// app derives it from `transport::State` (`matches!(state, State::Paused)`) and the two agree,
/// because `transport_word` prints `PAUSED` for exactly that state — the transient words
/// (`PAUSING`, `RESUME`, ...) are "not paused" for the `start` slot's drawing.
fn view<'a>(
    title: &'a str,
    elapsed: u32,
    total: u32,
    bar_cell: u32,
    word: &'a str,
) -> surface::View<'a> {
    surface::View {
        title,
        elapsed_samples: elapsed,
        total_samples: total,
        bar_cell: surface::BarCell::new(bar_cell),
        shows_play: word == "PAUSED" || word == "IDLE",
        state_word: word,
        focus: None,
    }
}

/// A synthetic track length in samples: 576 s at the build's own `geometry::RATE_HZ`, which is the
/// `9:36` the clock prints. It is not the baked album's length (`assets::TOTAL_SAMPLES`): these legs
/// draw frames from values they choose, so they read nothing from whichever album was baked.
const TOTAL: u32 = 576 * geometry::RATE_HZ;

/// The title the legs use when they need *a* title and nothing more particular about it. Synthetic
/// input, invented for these legs: it names no track or album, and a different baked album changes
/// neither it nor what the legs prove. It fits the title box with room to spare.
const TITLE_SYNTHETIC: &str = "Synthetic Song";

/// A synthetic title far wider than any title box, for the legs about cutting a line to its box.
const TITLE_TOO_LONG: &str = "Synthetic Song: An Unreasonably Long Title for Any Box";

/// The three static layers, in the order `Painted::new` composes them: the scene's backing into the
/// scene background, the band fills into the art background, and the icons into the foreground.
fn paint_static(ui: &mut surface::Surface, canvas: &mut Canvas) {
    let mut writes = surface::Writes::new();
    surface::Surface::paint_blank(&mut writes);
    canvas.apply(&writes);
    ui.paint_static(&mut writes);
    canvas.apply(&writes);
    ui.paint_icons(&mut writes);
    canvas.apply_stacked(&writes);
}

/// The boot frame: the band stack, the region, the control drawings, the first title, `0:00` and a
/// bar at its first cell. This is the composite a reviewer can read and the one a human validates on
/// the ROM, so it is checked here first, in the same cells.
///
/// The `start` slot shows its **pause** drawing here (character `B`): the boot view is a running
/// transport, and §5.3's ruling is that the control draws the action a press performs. A paused frame
/// draws `P` in the same cell — `a_pause_swaps_the_start_slot_and_writes_one_cell` is that leg.
#[test]
fn the_boot_frame_is_the_declared_band_stack_with_a_title_in_it() {
    let mut ui = surface::Surface::new();
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();

    surface::Surface::paint_blank(&mut writes);
    assert_eq!(
        writes.len(),
        480,
        "the region is 30 x 16 cells and nothing else"
    );
    ui.paint_static(&mut writes);
    assert_eq!(
        writes.len(),
        120,
        "two always-shown bands of 60 cells compose the background layer"
    );
    ui.paint_icons(&mut writes);
    let item_cells: u32 = layout::ITEM_SLOTS.iter().map(|s| s.wt * s.ht).sum();
    assert_eq!(
        (writes.len(), item_cells),
        (12, 12),
        "the foreground layer's static content is one 2x2 drawing per declared item (CHROME-ART-3)"
    );
    assert_eq!(writes.dropped(), 0);

    paint_static(&mut ui, &mut canvas);
    assert!(ui.update(&view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING"), &mut writes));
    canvas.apply_stacked(&writes);

    // The bands: the region on top, the title band with a title and a bar, the chrome beneath.
    assert_eq!(
        canvas.row(0),
        "_".repeat(30),
        "the region is not flat-filled"
    );
    assert_eq!(canvas.row(layout::REGION.rows - 1), "_".repeat(30));
    // The title band is two rows: the text on the upper, §6's bar along the lower (§5.0's B row).
    // Both rows are asserted in full, because the bug this leg was tightened after drew row 0
    // correctly and row 1 from the wrong offset — and a substring assertion could not see it.
    let title_row = layout::BANDS[1].screen_row;
    // Built rather than typed: a hand-counted row of thirty characters is how a test ends up
    // asserting its own arithmetic instead of the screen's. `TITLE_TEXT` is 20 cells, `BAR` 10.
    let title_element = surface::TITLE.expect("variant B declares title_text");
    let title_cells = (layout::ELEMENTS[title_element].w / chrome::TILE_PX) as usize;
    let bar_cells = (layout::ELEMENTS[surface::BAR].w / chrome::TILE_PX) as usize;
    // A space draws no glyph, so its cell shows the band's fill — `-` in this grid, like the padding.
    let title = TITLE_SYNTHETIC.replace(' ', "-");
    assert_eq!(
        canvas.row(title_row),
        format!(
            "{title}{}{}",
            "-".repeat(title_cells - title.len()),
            "-".repeat(bar_cells)
        ),
        "the title band's upper row is not the title then its fill"
    );
    assert_eq!(
        canvas.row(title_row + 1),
        format!(
            "{title}{}{}",
            "-".repeat(title_cells - title.len()),
            ":".repeat(bar_cells)
        ),
        "the title's lower tile row is missing, or the bar is not the band's last ten cells"
    );
    // The chrome band, two rows down: the clock, the debug state word, then the control drawings in
    // their slots.
    let chrome_row = canvas.row(layout::BANDS[0].screen_row);
    // The state word is debug chrome (§5.3's 2026-11-27 ruling): with the `state-word` feature off
    // the nine `keylabels` cells are never drawn, so they keep the band fill — which is the whole
    // shape the flip to off will have, asserted here in both builds rather than only in the one that
    // happens to be the default today.
    #[cfg(feature = "state-word")]
    const LABELS: &str = "PLAYING==";
    #[cfg(not(feature = "state-word"))]
    const LABELS: &str = "=========";
    // The clock is nine characters in a twelve-cell box: the cells it does not use keep the band's
    // own fill rather than being blanked to the backdrop, which is what the `===` run is.
    assert_eq!(
        &chrome_row[..9],
        "0:00/9:36",
        "the clock is not at the left of its box"
    );
    assert_eq!(
        &chrome_row[9..12],
        "===",
        "the clock's spare cells did not keep the band fill"
    );
    assert_eq!(
        &chrome_row[12..21],
        LABELS,
        "the state word is not beside the clock (or its cells did not keep the band fill when the debug feature is off)"
    );
    // ALBUM-UI.md §4.1: three items, 2x2 boxes at 21 / 24 / 27 since CHROME-ART-3 (centred on the
    // bar above them), so one cell between boxes keeps the band fill. `B` is the pause bars, i.e. a
    // running transport; the ring order is the drawn order, which is what `item-order-not-slot-order`
    // keeps true at bake time.
    assert_eq!(
        &chrome_row[21..30],
        "<<=BB=>>=",
        "the three item drawings are not in their declared cells, in ring order"
    );
    // And the chrome's second tile row: the same text, and the drawings' lower halves, because a
    // 16x16 drawing covers both of the band's tile rows.
    assert_eq!(
        canvas.row(layout::BANDS[0].screen_row + 1),
        format!("0:00/9:36==={LABELS}<<=BB=>>="),
        "the chrome band's lower row is not the glyphs' second tile row then the drawings' lower halves (R8's zero state: no caret)"
    );

    canvas.print("boot frame");
}

/// §5.1's rule 2, as a number: a frame that changed nothing writes nothing; a track change writes one
/// element; a state change writes one band.
#[test]
fn a_still_frame_writes_nothing_and_a_track_change_writes_one_element() {
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    let mut canvas = Canvas::new();
    paint_static(&mut ui, &mut canvas);

    assert!(ui.update(&view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING"), &mut writes));
    assert!(
        !ui.update(&view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING"), &mut writes),
        "a frame that changed nothing asked for {} writes",
        writes.len()
    );

    // A different title: only the cells whose glyph differs, and never more than the element's 40.
    assert!(ui.update(
        &view("The Lengthening Day", 0, TOTAL, 0, "PLAYING"),
        &mut writes
    ));
    assert!(
        writes.len() <= 40,
        "a title change wrote {} cells, more than `title_text` has",
        writes.len()
    );

    // A paused transport: the state word's cells, in the chrome band only.
    assert!(ui.update(
        &view("The Lengthening Day", 0, TOTAL, 0, "PAUSED"),
        &mut writes
    ));
    let label_row = (layout::ELEMENTS[surface::KEYLABELS].y / 8) as u8;
    for w in writes.as_slice() {
        assert!(
            w.y == label_row || w.y == label_row + 1,
            "the state word wrote outside its element's two tile rows"
        );
    }
}

/// The clock advances one second at a time — no divide per frame, and no redraw until a displayed
/// digit changes (§5.2's cadence rule for the clock).
#[test]
fn the_clock_bumps_on_whole_seconds_and_never_repaints_between_them() {
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    let rate = geometry::RATE_HZ;

    ui.update(&view("T", 0, TOTAL, 0, "PLAYING"), &mut writes);
    assert_eq!(ui.shown_seconds(), 0);

    // Half a second in: nothing changes.
    assert!(
        !ui.update(&view("T", rate / 2, TOTAL, 0, "PLAYING"), &mut writes),
        "a sub-second step repainted"
    );
    assert_eq!(ui.shown_seconds(), 0);

    // One second in: at most the two digit cells that changed (§10.2 prices this at 2-4 tiles).
    assert!(ui.update(&view("T", rate, TOTAL, 0, "PLAYING"), &mut writes));
    assert_eq!(ui.shown_seconds(), 1);
    assert!(writes.len() <= 4, "one second cost {} cells", writes.len());

    // A jump lands on the right second rather than counting frames: 12 s in one step reads 0:12.
    ui.update(&view("T", 12 * rate, TOTAL, 0, "PLAYING"), &mut writes);
    assert_eq!(ui.shown_seconds(), 12);
}

/// A new visit restarts the clock. §4.4's "0 at a track start" is what makes a skip's title band and
/// its clock agree, and a subtraction of samples would show it going backwards.
#[test]
fn a_new_visit_restarts_the_clock() {
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    let mut canvas = Canvas::new();
    paint_static(&mut ui, &mut canvas);
    let rate = geometry::RATE_HZ;

    ui.update(&view("T", 30 * rate, TOTAL, 30, "PLAYING"), &mut writes);
    canvas.apply_stacked(&writes);
    assert_eq!(ui.shown_seconds(), 30);
    assert!(
        canvas
            .row(layout::BANDS[0].screen_row)
            .starts_with("0:30/9:36")
    );

    // A skip: the visit's sample count restarts at 0 rather than continuing.
    ui.update(&view("T", 0, TOTAL, 0, "PLAYING"), &mut writes);
    canvas.apply_stacked(&writes);
    assert_eq!(ui.shown_seconds(), 0);
    let chrome_row = canvas.row(layout::BANDS[0].screen_row);
    assert!(
        chrome_row.starts_with("0:00/9:36"),
        "the clock did not restart: {chrome_row:?}"
    );
}

/// §6's bar: the filled pixel boundary is the cell count, the column it lands in is `cell / 8`, and a
/// full bar is exactly the element's width. Every fill position is walked, because the bar is the one
/// element whose every frame is a different picture.
#[test]
fn the_bar_fills_left_to_right_and_stops_at_its_box() {
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    let bar = &layout::ELEMENTS[surface::BAR];
    let bar_col = bar.x / chrome::TILE_PX;
    let bar_row = (bar.y / chrome::TILE_PX) as u8;
    let cols = (bar.w / chrome::TILE_PX) as usize;

    // The bar's drawn state across frames: a frame writes only the columns that changed, so the
    // assertion has to be about what the *map* holds, not about one batch.
    let mut per_column = [0u32; surface::MAX_BAR_COLS];
    for cell in 0..=layout::BAR_CELLS {
        ui.update(&view("T", 0, TOTAL, cell, "PLAYING"), &mut writes);
        for w in writes.as_slice() {
            if w.y == bar_row && w.x as u32 >= bar_col {
                per_column[(w.x as u32 - bar_col) as usize] = (w.tile - chrome::BAR_FIRST) as u32;
            }
        }
        if cell == 0 {
            assert_eq!(
                per_column[..cols].iter().sum::<u32>(),
                0,
                "the first frame wrote fill into an empty bar"
            );
            continue;
        }
        let boundary = (cell * layout::BAR_CELL_PX) / chrome::TILE_PX;
        for (i, filled) in per_column[..cols].iter().enumerate() {
            let want = if (i as u32) < boundary {
                chrome::TILE_PX
            } else if i as u32 == boundary {
                (cell * layout::BAR_CELL_PX) % chrome::TILE_PX
            } else {
                0
            };
            assert_eq!(
                *filled, want,
                "at cell {cell}, column {i} is not {want} px of fill"
            );
        }
    }
    assert_eq!(
        layout::BAR_CELLS * layout::BAR_CELL_PX,
        bar.w,
        "the bar's cell grid does not fill its declared box"
    );
    assert_eq!(chrome::bar_tile(chrome::TILE_PX), chrome::BAR_FIRST + 8);
}

/// §9.3's walk, shared by the two legs below: one position walk over one track length at one stride,
/// and the counts both claims need. It is a position walk rather than a cell walk because what is being
/// held is a rate — `the_bar_fills_left_to_right_and_stops_at_its_box` above is the drawing leg.
///
/// Three things keep it a fixture rather than a tautology:
/// - **the stride varies** (one sample, one mixer period, and a deliberately awkward 7). A cap that
///   depended on how the position happened to be advanced would pass one stride and fail the next, and
///   the shell's stride is a mixer period — the worst of the three for a rate limiter;
/// - **the lengths straddle the boundary the defect lives on**, 30 s down to 10 ms, including the exact
///   row §9.3 records as the worst (1 s) and the row that passed (3 s);
/// - **the end position is always sampled**: `position::paint_position` returns `total` at the end of a
///   track, which is why the `position:` ledger can compare against `total_samples`. The walk ends there
///   whatever the stride, so an awkward stride cannot stop one sample short and call the bar incomplete
///   for the wrong reason.
struct BarWalk {
    /// Displayed second → moves of the bar's **own rate** inside it. The end-of-track pass is not in
    /// here: filling at the end is one boundary event per visit, not a rate.
    per_second: std::collections::BTreeMap<u32, u32>,
    /// The cell the visit's last position published.
    final_cell: u32,
    /// A published cell lower than the one before it, inside one visit.
    went_backwards: bool,
    /// A published cell ahead of what the raw sample-position conversion gives at the same position.
    ran_ahead: bool,
}

fn walk_published_bar(total: u32, recip: u32, stride: u32) -> BarWalk {
    let rate = geometry::RATE_HZ;
    let mut walk = BarWalk {
        per_second: std::collections::BTreeMap::new(),
        final_cell: 0,
        went_backwards: false,
        ran_ahead: false,
    };
    let mut prev = surface::BarCell::from_displayed_second(0, total, recip);
    let mut pos = stride;
    while pos < total {
        let cell = surface::BarCell::from_displayed_second(pos, total, recip);
        if cell.get() < prev.get() {
            walk.went_backwards = true;
        }
        if cell.get() > surface::BarCell::from_samples(pos, recip).get() {
            walk.ran_ahead = true;
        }
        if cell.get() > prev.get() {
            *walk.per_second.entry(pos / rate).or_insert(0) += 1;
        }
        prev = cell;
        pos += stride;
    }
    let cell = surface::BarCell::from_displayed_second(total, total, recip);
    if cell.get() < prev.get() {
        walk.went_backwards = true;
    }
    walk.final_cell = cell.get();
    walk
}

/// The lengths both legs walk: 30 s down to 10 ms, straddling the ~1 s boundary §9.3's table records.
/// The bake's own reciprocal is used per length, so the cells these walks see are the cells a real track
/// has — not a restatement of the arithmetic.
fn bar_lengths() -> [(u32, &'static str); 7] {
    let rate = geometry::RATE_HZ;
    [
        (30 * rate, "30 s — the product album's shape"),
        (3 * rate, "3 s — §9.3's row that passed"),
        (2 * rate, "2 s"),
        (1 * rate, "1 s — §9.3's worst row"),
        (rate / 2, "0.5 s"),
        (rate / 4, "0.25 s — five cells per audio period uncapped"),
        (
            rate / 100,
            "10 ms — one padded period, and no displayed second at all",
        ),
    ]
}

/// The strides: a single sample, one mixer period (what the seam advances per frame), and a stride that
/// never lands on a second boundary.
fn bar_strides() -> [u32; 3] {
    [1, geometry::RATE_HZ / 64, 7]
}

/// **What the bar owes the listener: it follows the song, and it is full when the track ends.** That is
/// the intent ALBUM-UI.md §9.3's cap exists to serve, and it is stated as its own leg so the cap is
/// never mistaken for the point. Inside one visit the published cell never goes backwards and never runs
/// ahead of what the raw conversion gives at the same position; at the end of a track of a second or more
/// it is the last cell of the grid. That maximum comes from the same §6 conversion the pack gate pins
/// (`bar_cell_has_the_four_properties_on_the_baked_reciprocals`), so it is `BAR_CELLS - 1` and the cap
/// must not move it.
///
/// Below a second the expectation inverts on §9.3 clause 4, and it inverts *because* of this rule rather
/// than in spite of it: a sub-second visit has no displayed second, so it has no bar for the same reason
/// it has no clock digits — its `0:00` and its empty bar are one state, not two defects. Filling at the
/// end of a 10 ms visit would be a 0→full flip per visit, and a sub-second album has more visits than it
/// has seconds.
#[test]
fn the_published_bar_cell_follows_the_song_and_is_full_at_the_end_of_its_track() {
    let rate = geometry::RATE_HZ;
    for (total, label) in bar_lengths() {
        let recip = nodiv::bar_recip(total, layout::BAR_CELLS);
        assert_eq!(
            surface::BarCell::from_displayed_second(0, total, recip).get(),
            0,
            "{label}: the bar did not start empty at position 0"
        );
        for stride in bar_strides() {
            let walk = walk_published_bar(total, recip, stride);
            assert!(
                !walk.went_backwards,
                "{label} at stride {stride}: the published bar went backwards inside one visit"
            );
            assert!(
                !walk.ran_ahead,
                "{label} at stride {stride}: the published bar ran ahead of the position it reports"
            );
            if total >= rate {
                let want = nodiv::bar_cell(total, recip);
                assert!(
                    want >= layout::BAR_CELLS - 1,
                    "{label}: the end-of-track conversion is {want}, below the last cell of the grid"
                );
                assert_eq!(
                    walk.final_cell, want,
                    "{label}: a track of a second or more did not end at the end of its bar",
                );
            } else {
                assert_eq!(
                    walk.final_cell, 0,
                    "{label}: a sub-second track moved the bar — §9.3 clause 4 says its bar stays empty, exactly as its clock stays at 0:00"
                );
            }
        }
    }
}

/// **…and it moves at most once per displayed second, whatever the track's length** (ALBUM-UI.md §9.3
/// clause 1). The rate rule is what keeps the leg above affordable rather than a per-frame chrome: the
/// bar's own change rate is `BAR_CELLS / length`, so a short track asks for a present per column — and
/// §9.3's bisection found the mechanism (a `refresh_surface` → `commit` halt of up to 280,896 c, longer
/// than one audio period) at 23 underflows on a 1 s track against 0 on a 3 s one, and found the bar was
/// the differentiator by freezing it: the same 1 s track went 23 → 0 and `commits` 554 → 32.
///
/// The count is asserted against the fixture, not merely bounded: every **interior** displayed second of
/// a ≥ 1 s track moves the bar exactly once, and no other second moves it at all. So a cap that froze the
/// bar fails here as surely as one that let one second carry two moves.
#[test]
fn the_published_bar_cell_moves_at_most_once_per_displayed_second() {
    let rate = geometry::RATE_HZ;
    for (total, label) in bar_lengths() {
        let recip = nodiv::bar_recip(total, layout::BAR_CELLS);
        for stride in bar_strides() {
            let walk = walk_published_bar(total, recip, stride);
            for (second, moves) in &walk.per_second {
                assert!(
                    *moves <= 1,
                    "{label} at stride {stride}: displayed second {second} moved the published bar {moves} times — §9.3 clause 1",
                );
            }
            let want = if total >= rate { total / rate - 1 } else { 0 };
            assert_eq!(
                walk.per_second.len(),
                want as usize,
                "{} at stride {}: {} displayed seconds moved the bar; the track's own seconds say {want}",
                label,
                stride,
                walk.per_second.len(),
            );
        }
    }
}
/// The control for the leg above: the same positions through the **uncapped** conversion, on
/// §9.3's worst short row. Without this, the cap leg could be satisfied by a derivation that simply
/// never moved, and the reason §9.3 exists — a bar that moves 320 times a second on a 0.25 s track,
/// each move a map write and a present — would stop being visible to a gate the moment it was fixed.
#[test]
fn the_uncapped_cell_is_what_the_cap_exists_to_stop() {
    let rate = geometry::RATE_HZ;
    let total = rate / 4;
    let recip = nodiv::bar_recip(total, layout::BAR_CELLS);
    let period = rate / 64; // one mixer period: what the seam advances per frame
    let mut uncapped = 0u32;
    let mut capped = 0u32;
    let mut prev_raw = surface::BarCell::from_samples(0, recip);
    let mut prev_cap = surface::BarCell::from_displayed_second(0, total, recip);
    let mut pos = period;
    while pos <= total {
        let raw = surface::BarCell::from_samples(pos, recip);
        if raw.get() > prev_raw.get() {
            uncapped += 1;
        }
        prev_raw = raw;
        let cap = surface::BarCell::from_displayed_second(pos, total, recip);
        if cap.get() > prev_cap.get() {
            capped += 1;
        }
        prev_cap = cap;
        pos += period;
    }
    assert_eq!(
        capped, 0,
        "a quarter-second track moved the capped bar {capped} times"
    );
    assert!(
        uncapped >= 5,
        "the uncapped bar moved {uncapped} times on a 0.25 s track — §9.3's row says five cells per \
         audio period, so this control no longer measures what it is named for"
    );
}

/// §5.5's one-line rule at the bound a cell-addressed renderer has: no drawn line is longer than its
/// box, the marker is always three ASCII periods, and a line that fits is untouched.
#[test]
fn a_drawn_line_never_exceeds_its_box_and_the_marker_is_three_periods() {
    assert_eq!(surface::ELLIPSIS, "...");
    for cols in 4..=30usize {
        for text in [
            "",
            "i",
            TITLE_SYNTHETIC,
            "The Lengthening Day (Remastered)",
            "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii",
        ] {
            let line = surface::line_for(text, cols);
            assert!(
                line.chars() <= cols,
                "{text:?} at {cols} cells drew {} characters",
                line.chars()
            );
            if line.cut() {
                assert!(
                    line.as_str().ends_with("..."),
                    "{:?} is cut without a marker",
                    line.as_str()
                );
                assert_eq!(line.chars(), cols, "a cut line does not fill its box");
            } else {
                assert_eq!(line.as_str(), text, "a fitting line was changed");
            }
        }
    }
    // Three cells hold the marker and nothing else; two cannot hold it, and that is the state
    // `title-fit` refuses at bake time rather than a line a ROM draws.
    assert_eq!(surface::line_for("abcd", 3).as_str(), "...");
    assert_eq!(surface::line_for("abcd", 2).as_str(), "");
}

/// The two bounds agree where §5.5's advance verdict is the stricter one, and the drawing rule is the
/// stricter one everywhere else — the claim `surface.rs`'s module docs make. On this face every
/// advance is ≤ 8 px, so the cell bound is never looser; this leg pins the relationship rather than
/// restating it.
#[test]
fn the_drawing_bound_is_the_stricter_of_the_two_fit_bounds() {
    let title = &layout::ELEMENTS[surface::TITLE.expect("variant B declares title_text")];
    let cols = (title.w / chrome::TILE_PX) as usize;
    let mut cell_bound_won = 0;
    for text in [
        TITLE_SYNTHETIC,
        TITLE_TOO_LONG,
        "iiiiiiiiiiiiiiiiiiiiiiiiiiii",
        "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
    ] {
        let elided = glyphs::elide(text, title.w, 0);
        let line = surface::line_for(text, cols);
        assert!(
            glyphs::measure(elided.text) <= title.w,
            "the advance elision produced a line wider than the box"
        );
        if elided.text.len() > line.chars() {
            cell_bound_won += 1;
        }
        assert!(
            glyphs::measure(line.as_str()) <= title.w,
            "the drawn line is wider than the box by advance: {:?}",
            line.as_str()
        );
    }
    assert!(
        cell_bound_won > 0,
        "no sample exercised the case where the cell bound is stricter, so this leg proves nothing"
    );
}

/// §5.3's tile counts are the pool audit's terms, and the icons are distinguishable by shape (not by
/// hue, which §5.6 forbids as a sole carrier). Since `CHROME-ART-3` the item drawings are OBJ, so
/// the BG chrome term is the fills alone, and each drawing is 2x2 tiles in the OBJ term.
#[test]
fn the_authored_tiles_are_the_declared_pool_terms_and_are_distinct() {
    assert_eq!(
        chrome::FILL_TILES + chrome::FOCUS_TILES,
        layout::POOL_CHROME_DECLARED as usize,
        "the BG chrome tiles (the fills; the item drawings are OBJ) and §5.1's declared term disagree"
    );
    assert_eq!(chrome::ICON_TILES, layout::OBJ_ICON_TILES as usize);
    assert_eq!(chrome::BAR_TILES, layout::BAR_PATTERN_TILES as usize);
    let mut seen: Vec<&[[u8; chrome::TILE_BYTES]]> = Vec::new();
    for icon in [
        chrome::ICON_PLAY,
        chrome::ICON_PAUSE,
        chrome::ICON_PREV,
        chrome::ICON_NEXT,
    ] {
        let first = icon as usize;
        let drawing = &chrome::TILES[first..first + chrome::ICON_TILES_EACH];
        assert!(
            !seen.iter().any(|t| *t == drawing),
            "two control drawings share a bitmap"
        );
        seen.push(drawing);
    }
    // One drawing per declared item, plus the `play_pause` item's second one: that pair is two
    // drawings for one item (§5.3, ruled 2026-11-27), which is why this is `+ 1` and not `==`.
    assert_eq!(layout::ITEM_SLOTS.len() + 1, chrome::ICON_DRAWINGS);
    assert_eq!(chrome::ICON_TILES_EACH, 4, "a 16x16 drawing is 2x2 tiles");
    for slot in &layout::ITEM_SLOTS {
        assert!(
            chrome::icon_for_slot(slot.id).is_some(),
            "{} has no icon",
            slot.id
        );
    }
}

/// **AP-4's control-art fixture, as this tree can witness it: the play/pause pair is told apart by
/// shape alone, with colour removed.**
///
/// The two drawings are 1bpp — one lit value and transparency — so hue is already out of them; what
/// the leg checks is the thing a palette cannot supply. A pair that differed only in hue would pass
/// every tile-index and pool-sum leg above while failing §5.6's actual rule, so this reads the
/// silhouettes: both have ink, they are not the same shape, and the function the surface calls maps a
/// paused transport to the triangle and a running one to the bars.
#[test]
fn the_play_and_pause_icons_differ_by_shape_with_colour_removed() {
    fn silhouette(tile: u16) -> [u8; 8] {
        let mut rows = [0u8; 8];
        for (y, row) in rows.iter_mut().enumerate() {
            let mut bits = 0u8;
            for x in 0..8 {
                let byte = chrome::TILES[tile as usize][y * 4 + x / 2];
                let value = if x % 2 == 0 { byte & 0x0F } else { byte >> 4 };
                if value != 0 {
                    bits |= 1 << x;
                }
            }
            *row = bits;
        }
        rows
    }

    let play = silhouette(chrome::ICON_PLAY);
    let pause = silhouette(chrome::ICON_PAUSE);
    assert!(
        play.iter().any(|row| *row != 0),
        "the play drawing is blank"
    );
    assert!(
        pause.iter().any(|row| *row != 0),
        "the pause drawing is blank"
    );
    assert_ne!(
        play, pause,
        "the two transport drawings have the same silhouette — colour removed, they say nothing"
    );
    // Not merely different: the pause drawing is two solid vertical bars, so at least one row must
    // differ in more than one pixel. A pair that differed by a single pixel would satisfy `assert_ne`
    // and be unreadable at 1x, which is §5.6's second edition.
    assert!(
        play.iter()
            .zip(pause.iter())
            .any(|(a, b)| (a ^ b).count_ones() >= 2),
        "the two drawings differ by at most one pixel per row — indistinguishable at the device's scale"
    );
    assert_eq!(
        chrome::transport_icon(true),
        chrome::ICON_PLAY,
        "a paused transport does not draw the play triangle"
    );
    assert_eq!(
        chrome::transport_icon(false),
        chrome::ICON_PAUSE,
        "a running transport does not draw the pause bars"
    );
}

/// §5.3's play/pause indication at the surface: a transport change swaps **one** cell — the `start`
/// slot's drawing — and an unchanged state writes nothing at all.
///
/// The debug word is deliberately the same in both views, so the only thing that can differ is the
/// icon: this leg is about the indication the plan keeps when the feature flips off.
#[test]
fn a_pause_swaps_the_start_slot_and_writes_one_cell() {
    let mut ui = surface::Surface::new();
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();
    paint_static(&mut ui, &mut canvas);

    let mut running = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING");
    running.shows_play = false;
    let mut paused = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING");
    paused.shows_play = true;

    assert!(ui.update(&running, &mut writes));
    let start = layout::ITEM_SLOTS
        .iter()
        .position(|slot| slot.id == "play_pause")
        .expect("variant B declares a play_pause item");
    assert_eq!(
        ui.icons()[start],
        chrome::ICON_PAUSE,
        "a running transport left the play triangle in the start slot"
    );
    assert!(
        !ui.update(&running, &mut writes),
        "a still running frame repainted"
    );

    assert!(ui.update(&paused, &mut writes));
    let slot = &layout::ITEM_SLOTS[start];
    assert_eq!(
        writes.len(),
        (slot.wt * slot.ht) as usize,
        "a pause wrote {} cells; the word is unchanged, so only the start icon's box may move",
        writes.len()
    );
    for (i, w) in writes.as_slice().iter().enumerate() {
        let (dx, dy) = (i as u32 % slot.wt, i as u32 / slot.wt);
        assert_eq!(
            (
                w.x as u32 * chrome::TILE_PX,
                w.y as u32 * chrome::TILE_PX,
                w.tile
            ),
            (
                slot.px_x + dx * chrome::TILE_PX,
                slot.px_y + dy * chrome::TILE_PX,
                chrome::icon_cell_tile(chrome::ICON_PLAY, dx, dy)
            ),
            "the pause did not write the play triangle's cell ({dx}, {dy}) in the start item's box"
        );
    }
    let written = &writes.as_slice()[0];
    assert_eq!(
        (
            written.x as u32 * chrome::TILE_PX,
            written.y as u32 * chrome::TILE_PX
        ),
        (slot.px_x, slot.px_y),
        "the swapped drawing did not land in the declared start slot"
    );
    assert_eq!(ui.icons()[start], chrome::ICON_PLAY);
    assert!(
        !ui.update(&paused, &mut writes),
        "a still paused frame repainted"
    );
}

/// **`BOOT` F11's chrome half (ALBUM-UI.md §7.2): the prompt shows the play triangle, and no pause bar.**
/// §7.2 says the chrome at the prompt is "up and inert", with "the play/pause icon
/// show[ing] the **play triangle** (`Paused`-equivalent: a press starts audio)". `Idle` is not `Paused` —
/// it has no ring head and no frozen chain — so the icon's rule is not the state's name but the action a
/// press performs, which is why the field is `shows_play` and not `paused`.
///
/// The ROM half of the rule is `chrome_shows_play` in `album_play_main.rs` (`Paused | Idle`), and
/// `make album-test` reads the printed `icon=play` off the prompt line. What is pinned here is the drawing
/// half, both directions: that the bit the shell passes leaves the triangle in the declared slot with no
/// pause bar anywhere on the frame, that the other bit moves exactly that one cell, and that holding the
/// prompt afterwards costs nothing.
#[test]
fn the_boot_prompt_shows_the_play_triangle_and_only_the_bit_moves_it() {
    let mut ui = surface::Surface::new();
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();
    paint_static(&mut ui, &mut canvas);
    let start = layout::ITEM_SLOTS
        .iter()
        .position(|slot| slot.id == "play_pause")
        .expect("variant B declares a play_pause item");
    let slot = &layout::ITEM_SLOTS[start];

    // The prompt frame, built as `album_play_main.rs` builds it: the clock at 0:00, the bar at its first
    // cell, the word `IDLE`, and the triangle because the next press starts audio. It is the first frame
    // with content in it, so this leg starts from the authored band — the thing the firmware actually diffs
    // against. The authored `play_pause` drawing is the triangle too, which is why the claim here is about
    // what ends up on the map and about the negative case, not about a cell count for the first frame.
    let mut prompt = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "IDLE");
    prompt.shows_play = true;
    assert!(
        ui.update(&prompt, &mut writes),
        "the prompt frame wrote nothing at all, so it is not the frame the listener sees"
    );
    assert!(
        !writes
            .as_slice()
            .iter()
            .any(|w| w.tile == chrome::ICON_PAUSE),
        "the prompt drew pause bars: a frame whose next press starts audio must not promise a pause"
    );
    assert_eq!(
        ui.icons()[start],
        chrome::ICON_PLAY,
        "the start slot does not hold the play triangle at the prompt (§7.2's inert chrome)"
    );
    assert!(
        !ui.update(&prompt, &mut writes),
        "a still-unstarted prompt repainted — the prompt is held for as long as the listener takes"
    );

    // The negative half, which is the part that makes the one above mean anything: the triangle is there
    // because the shell asked for it. The same frame with the bit the firmware does **not** pass moves
    // exactly one cell — the start slot, to the pause bar.
    let mut started = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "IDLE");
    started.shows_play = false;
    assert!(
        ui.update(&started, &mut writes),
        "the started frame wrote nothing, so the bit is not what chooses the drawing"
    );
    assert_eq!(
        writes.len(),
        (slot.wt * slot.ht) as usize,
        "the started frame wrote {} cells; the word, clock, bar and title are identical, so only the start icon's box may move",
        writes.len()
    );
    let written = &writes.as_slice()[0];
    assert_eq!(
        (
            written.tile,
            written.x as u32 * chrome::TILE_PX,
            written.y as u32 * chrome::TILE_PX,
        ),
        (chrome::ICON_PAUSE, slot.px_x, slot.px_y),
        "the started frame's drawing is not the pause bar in the declared start slot"
    );
    assert_eq!(
        ui.icons()[start],
        chrome::ICON_PAUSE,
        "the surface's icon state does not agree with what it wrote"
    );
}

/// One pixel of a 16x16 sprite stored as four row-major 4bpp tiles (two tiles to a row).
fn sprite16_pixel(bytes: &[u8], x: usize, y: usize) -> u8 {
    let tile = (y / 8) * 2 + x / 8;
    let byte = bytes[tile * 32 + (y % 8) * 4 + (x % 8) / 2];
    if x % 2 == 0 { byte & 0x0F } else { byte >> 4 }
}

/// **#275: the focus ring is themed.** Its pixels are chrome palette roles — transparent plus the
/// roles `[chrome_ring]` declares, the stroke among them — so the ROM can load it with
/// `CHROME_PALETTE` and a theme change re-colours it. And because the ring is drawn on the item's box,
/// it must never cover a pixel of any item drawing: wherever a drawing has ink, the ring is
/// transparent. Both read the bytes the ROM uploads (`focus_ring::BYTES`, `chrome::TILES`).
#[test]
fn the_focus_ring_draws_theme_roles_and_never_covers_a_drawing() {
    let slot = |role: &str| {
        layout::CHROME_PALETTE_ROLES
            .iter()
            .position(|r| *r == role)
            .unwrap_or_else(|| panic!("{role} is not a palette role")) as u8
    };
    let transparent = slot("transparent");
    let allowed: Vec<u8> = layout::CHROME_RING_ROLES.iter().map(|r| slot(r)).collect();
    let stroke = slot(layout::CHROME_RING_STROKE);
    assert!(
        allowed.contains(&stroke),
        "the stroke is not one of the ring's roles"
    );
    let ring = &album_player::focus_ring::BYTES;
    let mut strokes = 0;
    for y in 0..16 {
        for x in 0..16 {
            let v = sprite16_pixel(ring, x, y);
            assert!(
                v == transparent || allowed.contains(&v),
                "ring pixel ({x}, {y}) draws palette slot {v}, which is not a role [chrome_ring] declares"
            );
            strokes += usize::from(v == stroke);
        }
    }
    assert!(strokes > 0, "the ring never draws its stroke role");
    for first in [
        chrome::ICON_PLAY,
        chrome::ICON_PAUSE,
        chrome::ICON_PREV,
        chrome::ICON_NEXT,
    ] {
        let drawing: Vec<u8> = chrome::TILES
            [first as usize..first as usize + chrome::ICON_TILES_EACH]
            .iter()
            .flatten()
            .copied()
            .collect();
        for y in 0..16 {
            for x in 0..16 {
                if sprite16_pixel(&drawing, x, y) != transparent {
                    assert_eq!(
                        sprite16_pixel(ring, x, y),
                        transparent,
                        "the ring covers drawing {first}'s ink at ({x}, {y})"
                    );
                }
            }
        }
    }
}

/// **ALBUM-UI.md §4.2 option C (UI-4): the ring is a 16x16 OBJ on the item's box.**
///
/// The ARM half hands `surface::focus_sprite_xy` to `Object::set_pos`, and that is a hardware fact a
/// host cannot read back — so what is pinned here is the *rule*: since `CHROME-ART-3` the sprite's
/// top-left is the item's own box origin (the box is the 16x16 drawing, the ring the same size), the
/// 16 px square is on the screen for every declared item, and the surface's write plan carries **no
/// indicator cell at all** because the caret is retired.
#[test]
fn the_focus_ring_is_centred_on_the_item_and_the_map_carries_no_indicator() {
    for (index, slot) in layout::ITEM_SLOTS.iter().enumerate() {
        let (x, y) = surface::focus_sprite_xy(index);
        assert_eq!(
            (x, y, slot.wt * chrome::TILE_PX, slot.ht * chrome::TILE_PX),
            (slot.px_x as i32, slot.px_y as i32, 16, 16),
            "the ring is not on the item's own 16x16 box"
        );
        assert!(
            x >= 0 && y >= 0,
            "the ring leaves the screen at the top or left"
        );
        assert!(
            x + 16 <= (layout::SCREEN_COLS * chrome::TILE_PX) as i32
                && y + 16 <= (layout::SCREEN_ROWS * chrome::TILE_PX) as i32,
            "the ring leaves the screen at the bottom or right"
        );
    }

    // The indicator is not on the map any more: a focus that appears or moves writes nothing.
    let mut ui = surface::Surface::new();
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();
    paint_static(&mut ui, &mut canvas);

    let zero = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING");
    // The first update paints the clock, the title and the bar; a second identical frame is the
    // still-frame case, and that is the baseline a focus move must not change.
    ui.update(&zero, &mut writes);
    assert!(!ui.update(&zero, &mut writes), "a still frame repainted");

    let mut first = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING");
    first.focus = Some(0);
    assert!(
        !ui.update(&first, &mut writes),
        "entering the focus wrote map cells; the indicator is an OBJ (R6/UI-4)"
    );

    let mut second = view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING");
    second.focus = Some(1);
    assert!(
        !ui.update(&second, &mut writes),
        "a focus move wrote map cells; the indicator is an OBJ (R6/UI-4)"
    );
}

/// The palettes (`CHROME-ART-1`): both banks are the generated role table, the slots past the
/// declared roles carry slot 0's value, the tiles draw the roles the spec names, and the "themed
/// sensibly" rule holds — every surface role reaches the declared contrast floor against the ink,
/// re-derived here in Rust from the generated values (the bake's Python is the other path). Contrast
/// is luminance, not hue, so the bar's fill (ink) reads against its track without telling hues apart
/// (§5.6's verifier).
#[test]
fn the_palettes_are_the_declared_roles_and_the_bar_reads_without_hue() {
    let roles = layout::CHROME_PALETTE_ROLES;
    assert_eq!(
        roles[0], "transparent",
        "slot 0 is the hardware's transparent index"
    );
    for bank in [&chrome::PALETTE_TEXT, &chrome::PALETTE_CHROME] {
        assert_eq!(*bank, layout::CHROME_PALETTE);
        for entry in &bank[roles.len()..] {
            assert_eq!(
                *entry, bank[0],
                "an undeclared palette entry is not slot 0's value (the backdrop)"
            );
        }
    }
    for (slot, role) in roles.iter().enumerate() {
        for other in &roles[slot + 1..] {
            assert_ne!(role, other, "a role is declared twice");
        }
    }

    // WCAG 2 contrast on the colour the screen shows: `preview::palette_rgb`'s 5→8-bit expansion.
    let luminance = |v: u16| -> f64 {
        let linear = |five: u16| -> f64 {
            let c8 = ((five << 3) | (five >> 2)) as f64 / 255.0;
            if c8 <= 0.04045 {
                c8 / 12.92
            } else {
                ((c8 + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(v & 0x1f)
            + 0.7152 * linear((v >> 5) & 0x1f)
            + 0.0722 * linear((v >> 10) & 0x1f)
    };
    let contrast = |a: u16, b: u16| -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    };
    let bank = &layout::CHROME_PALETTE;
    let ink = bank[layout::CHROME_CONTRAST_INK as usize];
    let floor = f64::from(layout::CHROME_CONTRAST_FLOOR_CENTI) / 100.0;
    for surface in layout::CHROME_CONTRAST_SURFACES {
        let ratio = contrast(ink, bank[surface as usize]);
        assert!(
            ratio >= floor,
            "ink on {} is {ratio:.2}:1, below the declared floor {floor}:1",
            roles[surface as usize]
        );
    }
    // The tiles draw what the spec names: every surface the chrome's fills and the bar's track use
    // is a role the contrast rule covers, so a fill cannot reach the screen unchecked.
    let surfaces = layout::CHROME_CONTRAST_SURFACES;
    let mut drawn = std::collections::BTreeSet::new();
    for tile in [
        chrome::FILL_SCENE,
        chrome::FILL_CHROME,
        chrome::FILL_TITLE,
        chrome::BAR_FIRST,
    ] {
        // With a backdrop (§8.1 R3) the region's backing is transparent and draws nothing: what
        // shows there is the album's picture, which is authored art and not a chrome role.
        if tile == chrome::FILL_SCENE && album_player::viz::BACKDROP {
            continue;
        }
        for byte in chrome::TILES[tile as usize] {
            drawn.insert(byte & 0x0F);
            drawn.insert(byte >> 4);
        }
    }
    for value in drawn {
        assert!(
            surfaces.contains(&value),
            "a chrome fill draws value {value} ({}), which the contrast rule does not cover",
            roles[value as usize]
        );
    }
    // The bar's fill is ink, and a full column is nothing but ink.
    for byte in chrome::TILES[chrome::bar_tile(8) as usize] {
        assert_eq!(
            byte,
            layout::CHROME_ROLE_INK | (layout::CHROME_ROLE_INK << 4)
        );
    }
}

/// `CHROME-ART-2`'s survival leg, read from the ROM's side: the selected skin is one the variant
/// declares, each fill tile is the generated pattern for its band, and each draws exactly as many
/// distinct roles as its declared mapping names (a remap that lost or merged a colour the skin did not
/// declare would draw a different count). The bake's own leg checks the per-role pixel sets; this one
/// checks that the tiles the ROM uploads are those tiles.
#[test]
fn the_fills_are_the_selected_skins_patterns() {
    assert!(
        layout::CHROME_SKINS.contains(&layout::CHROME_SKIN),
        "the baked skin {} is not one the variant declares",
        layout::CHROME_SKIN
    );
    for (i, band) in layout::CHROME_FILLS.iter().enumerate() {
        let tile = match *band {
            "chrome" => chrome::FILL_CHROME,
            "title" => chrome::FILL_TITLE,
            "scene" => chrome::FILL_SCENE,
            other => panic!("the skin names a fill ({other}) the chrome does not draw"),
        };
        let drawn = &chrome::TILES[tile as usize];
        // §8.1 R3: an album with a backdrop gives up the scene's backing, so BG3 shows through it.
        if tile == chrome::FILL_SCENE && album_player::viz::BACKDROP {
            assert!(
                drawn.iter().all(|&b| b == 0),
                "the album has a backdrop, and the region's backing still draws a pixel over it"
            );
            continue;
        }
        assert_eq!(
            drawn,
            &layout::CHROME_FILL_TILES[i],
            "the {band} fill is not the skin's generated tile"
        );
        let mut roles = std::collections::BTreeSet::new();
        for byte in drawn {
            roles.insert(byte & 0x0F);
            roles.insert(byte >> 4);
        }
        assert_eq!(
            roles.len(),
            usize::from(layout::CHROME_FILL_DISTINCT[i]),
            "the {band} fill ({}) draws {} roles; its mapping declares {}",
            layout::CHROME_FILL_PATTERNS[i],
            roles.len(),
            layout::CHROME_FILL_DISTINCT[i]
        );
    }
}

/// §5.6's "a scene cannot invalidate a measurement": the region's fills never touch a chrome cell,
/// and the surface's own writes never leave its two bands.
#[test]
fn the_scene_region_and_the_chrome_bands_cannot_overlap() {
    let mut writes = surface::Writes::new();
    surface::Surface::paint_blank(&mut writes);
    for w in writes.as_slice() {
        assert!(
            w.y < layout::REGION.rows as u8,
            "the scene wrote below its region: row {}",
            w.y
        );
        assert!(
            (w.x as u32) < layout::REGION.cols,
            "the scene wrote past its column"
        );
    }

    let mut ui = surface::Surface::new();
    ui.paint_static(&mut writes);
    ui.paint_icons(&mut writes);
    let chrome_row = layout::BANDS[0].screen_row;
    let title_row = layout::BANDS[1].screen_row;
    for w in writes.as_slice() {
        let y = w.y as u32;
        assert!(
            y == chrome_row || y == chrome_row + 1 || y == title_row || y == title_row + 1,
            "the surface wrote outside the two bands it owns: row {y}"
        );
    }
}

/// The composite, printed by the gate on request (`--nocapture`): the boot frame, then one frame
/// mid-track and paused. Not an assertion — the picture the assertions above are about, so a failure
/// has something to look at beside the numbers.
#[test]
fn the_composite_is_printable_for_a_human() {
    let mut ui = surface::Surface::new();
    let mut canvas = Canvas::new();
    paint_static(&mut ui, &mut canvas);
    let mut writes = surface::Writes::new();
    ui.update(&view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING"), &mut writes);
    canvas.apply_stacked(&writes);
    canvas.print("0:00, playing");

    ui.update(
        &view(TITLE_SYNTHETIC, 61 * geometry::RATE_HZ, TOTAL, 30, "PAUSED"),
        &mut writes,
    );
    canvas.apply_stacked(&writes);

    // The caret (ALBUM-UI.md §4.2, UI-1b): this frame is painted from a *fresh* surface, because the
    // canvas composes layers by skipping the foreground's transparent writes and so cannot resurrect
    // a cell here. The ROM does not draw this today — its shell passes `None` — but the picture is
    // what a human judging the indicator's salience needs to see.
    let mut focused_ui = surface::Surface::new();
    let mut focused = Canvas::new();
    paint_static(&mut focused_ui, &mut focused);
    let mut framed = view(TITLE_SYNTHETIC, 61 * geometry::RATE_HZ, TOTAL, 30, "PAUSED");
    framed.focus = Some(1);
    focused_ui.update(&framed, &mut writes);
    focused.apply_stacked(&writes);
    focused.print("1:01, paused, focus on play_pause (UI-1b: drawn, not yet supplied)");
    canvas.print("1:01, paused (bar at 30/80 > one third)");
}

/// **Every write names a tile that exists in the tileset it names.** The leg this file was missing.
///
/// agb copies a tile's bytes out of the tileset a `set_tile` names with a raw pointer
/// (`vram_manager.rs:962-1000`), and its bounds check lives in `TileSet::get_tile_data`, which that
/// path never calls. So an index that is valid for one tileset and not the other does not fault and
/// does not panic — it copies whatever follows the smaller tileset in ROM into VRAM. That is what
/// 2a PR-(3)'s first ROM did to every glyph: the atlas index went to the 18-tile chrome set, and the
/// screen showed correct positions with garbage glyphs. A picture cannot see this (both tilesets are
/// the same size in the picture); only the index can.
#[test]
fn every_write_names_a_tile_that_exists_in_the_tileset_it_names() {
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    let check = |writes: &surface::Writes, what: &str| {
        for w in writes.as_slice() {
            match w.source {
                surface::Source::Glyph => {
                    assert!(
                        w.tile < glyphs::ATLAS_TILES as u16,
                        "{what}: glyph tile {} is past the atlas's {} tiles",
                        w.tile,
                        glyphs::ATLAS_TILES
                    );
                    assert_ne!(
                        w.tile,
                        glyphs::BLANK_TILE,
                        "{what}: a glyph write names the blank sentinel"
                    );
                }
                surface::Source::Chrome => {
                    assert!(
                        w.tile < chrome::TILE_COUNT as u16,
                        "{what}: chrome tile {} is past the {} authored tiles",
                        w.tile,
                        chrome::TILE_COUNT
                    );
                }
                // The ART1 tileset is PR-(4b)'s; the map index is 10 bits by hardware.
                surface::Source::Art => assert!(w.tile < 1024, "{what}: art tile index is 10 bits"),
                surface::Source::Viz => assert!(
                    (w.tile as usize) < album_player::ui::scene::meter::TILE_COUNT,
                    "{what}: viz tile {} is past the {} authored tiles",
                    w.tile,
                    album_player::ui::scene::meter::TILE_COUNT
                ),
            }
        }
    };

    surface::Surface::paint_page(&mut writes);
    check(&writes, "the page fill");
    surface::Surface::paint_blank(&mut writes);
    check(&writes, "the scene's backing");
    ui.paint_static(&mut writes);
    check(&writes, "the background layer");
    ui.paint_icons(&mut writes);
    check(&writes, "the foreground icons");

    // A boot frame, a long title, every second of a minute, every bar cell, and every state word: the
    // four things whose tile indices are computed rather than declared.
    for (title, word) in [
        (TITLE_SYNTHETIC, "PLAYING"),
        (TITLE_TOO_LONG, "PAUSED"),
        ("iiiiiiiiiiiiiiiiiiiiiiiiiiii", "BUFFER"),
        ("", "SKIP"),
    ] {
        for second in [0u32, 7, 59, 61, 599] {
            for bar_cell in [0u32, 1, 40, layout::BAR_CELLS] {
                ui.update(
                    &view(title, second * geometry::RATE_HZ, TOTAL, bar_cell, word),
                    &mut writes,
                );
                check(&writes, "a frame");
            }
        }
    }
}

/// The bar's cell is **derived from the painted sample position**, not that position itself.
///
/// The two are both `u32`, and 2a PR-(3)'s first ROM passed a sample count straight to the draw
/// path: `paint_position` returns samples, `draw_bar` reads cells, so the bar filled every column
/// within one frame and stayed full. `BarCell` is a distinct type now, and this leg pins the
/// conversion's shape independently of any ROM wiring.
#[test]
fn the_bar_cell_is_derived_from_a_sample_position() {
    let recip = (((layout::BAR_CELLS as u64) << 32) / TOTAL as u64) as u32;
    let one_second = surface::BarCell::from_samples(geometry::RATE_HZ, recip).get();
    assert!(
        one_second <= 2,
        "one second of a {TOTAL}-sample track is {one_second} bar cells, not a sample count"
    );
    let half = surface::BarCell::from_samples(TOTAL / 2, recip).get();
    assert!(
        half.abs_diff(layout::BAR_CELLS / 2) <= 1,
        "half the track is {half} of {} cells",
        layout::BAR_CELLS
    );
    let end = surface::BarCell::from_samples(TOTAL, recip).get();
    assert!(
        end >= layout::BAR_CELLS - 1,
        "the end of the track is {end} of {} cells",
        layout::BAR_CELLS
    );
    // A cell a caller already has is clamped, never read as samples.
    assert_eq!(surface::BarCell::new(u32::MAX).get(), layout::BAR_CELLS);
}

/// The baked icons use the GBA's packing order: the **low** nibble is the left pixel of each pair.
/// This leg checks known rows of the play drawing's top-left tile, read from
/// `assets/sprites/play-icon.aseprite` (`CHROME-ART-3`). Neither the distinctness check nor the ASCII
/// composite can see a pair swap, because both read the packed bytes.
#[test]
fn authored_icon_tiles_pack_the_left_pixel_in_the_low_nibble() {
    let play = &chrome::TILES[chrome::ICON_PLAY as usize];
    // Rows 0..=2 are empty: the drawing's ink starts on row 3.
    assert_eq!(&play[0..12], &[0u8; 12]);
    // Row 3 is `...##...`: pixels x = 3 (the high nibble of byte 1) and x = 4 (the low nibble of
    // byte 2), which a swapped order would put at x = 2 and x = 5.
    assert_eq!(&play[12..16], &[0x00, 0x10, 0x01, 0x00]);
    // Row 5 is `...#####`: pixels x = 3..7, so bytes 1..3 are asymmetric in their pairs.
    assert_eq!(&play[20..24], &[0x00, 0x10, 0x11, 0x11]);
}

/// The composite names the tileset a write names. A glyph and a chrome tile share one 10-bit index
/// space; reading the index alone would turn the early punctuation glyphs into fills, bars and
/// icons. This is the picture's half of the `Source` fix.
#[test]
fn the_composite_names_the_tileset_a_write_names() {
    let glyph = surface::Write {
        x: 0,
        y: 0,
        tile: 0,
        bank: 0,
        source: surface::Source::Glyph,
    };
    let chrome = surface::Write {
        x: 0,
        y: 0,
        tile: 0,
        bank: 0,
        source: surface::Source::Chrome,
    };
    assert_ne!(
        tile_char(Some(&glyph)),
        tile_char(Some(&chrome)),
        "a glyph at tile 0 and the page fill at tile 0 must not draw the same cell"
    );

    // The layered renderer must apply the same rule: the page fill is a *chrome* tile 0, so a glyph
    // tile 0 is not transparent and its ink must survive the composite.
    let mut writes = surface::Writes::new();
    assert!(writes.push(surface::Write {
        x: 0,
        y: 0,
        tile: glyph.tile,
        bank: glyph.bank,
        source: glyph.source,
    }));
    let mut canvas = album_player::preview::Canvas::new();
    canvas.apply_layer(album_player::preview::LAYER_TEXT, &writes);
    let mut ink = false;
    for py in 0..8 {
        for px in 0..8 {
            if canvas.pixel(px, py).0 == 1 {
                ink = true;
            }
        }
    }
    assert!(
        ink,
        "a glyph tile 0 was skipped as if it were the chrome page fill"
    );
}

/// A dropped write is counted, and the batch's overflow counter belongs to the batch. A caller that
/// records a cell's new tile after a failed push would leave the map permanently behind, because the
/// next frame's diff would believe the cell was already written.
#[test]
fn a_full_batch_reports_what_it_dropped_and_clear_resets_the_count() {
    let mut writes = surface::Writes::new();
    let write = surface::Write {
        x: 0,
        y: 0,
        tile: chrome::FILL_PAGE,
        bank: 0,
        source: surface::Source::Chrome,
    };
    for _ in 0..surface::MAX_WRITES {
        assert!(
            writes.push(write),
            "a write inside the capacity was refused"
        );
    }
    assert_eq!(writes.len(), surface::MAX_WRITES);
    assert_eq!(writes.dropped(), 0);
    assert!(
        !writes.push(write),
        "an over-capacity write reported success"
    );
    assert_eq!(writes.dropped(), 1);
    writes.clear();
    assert!(writes.is_empty());
    assert_eq!(writes.dropped(), 0, "clear did not reset the batch's count");
}

/// The page fill writes every visible cell with a **real** zero tile (`FILL_PAGE`), not with agb's
/// reserved blank index. This is the host-side half of the Quick-Boot fix: the ROM no longer asks
/// VRAM to have been initialised before it ran.
#[test]
fn the_page_fill_covers_every_visible_cell_with_a_real_tile() {
    let mut writes = surface::Writes::new();
    surface::Surface::paint_page(&mut writes);
    assert_eq!(
        writes.len(),
        (layout::SCREEN_COLS * layout::SCREEN_ROWS) as usize
    );
    assert_eq!(writes.dropped(), 0);
    let mut seen = [[false; layout::SCREEN_COLS as usize]; layout::SCREEN_ROWS as usize];
    for w in writes.as_slice() {
        assert_eq!(w.tile, chrome::FILL_PAGE);
        assert_eq!(w.source, surface::Source::Chrome);
        assert!(!seen[w.y as usize][w.x as usize], "a cell was filled twice");
        seen[w.y as usize][w.x as usize] = true;
    }
    assert!(seen.iter().all(|row| row.iter().all(|seen| *seen)));
}

/// The foreground is transparent where it has no ink. The clock's spare cells are the page tile on
/// the text layer, so the pixel there is the chrome band's checker — not the backdrop, and not a
/// hole punched through the art. This is the layered composition the three-background split exists
/// for, checked at the one place a picture can see it cheaply.
#[test]
fn the_foreground_padding_shows_the_band_art_beneath() {
    let mut ui = surface::Surface::new();
    let mut canvas = album_player::preview::Canvas::new();
    let mut writes = surface::Writes::new();

    surface::Surface::paint_page(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_SCENE, &writes);
    surface::Surface::paint_blank(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_SCENE, &writes);

    surface::Surface::paint_page(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_CHROME, &writes);
    ui.paint_static(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_CHROME, &writes);

    surface::Surface::paint_page(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_TEXT, &writes);
    ui.paint_icons(&mut writes);
    canvas.apply_layer(album_player::preview::LAYER_TEXT, &writes);

    ui.update(&view(TITLE_SYNTHETIC, 0, TOTAL, 0, "PLAYING"), &mut writes);
    canvas.apply_layer(album_player::preview::LAYER_TEXT, &writes);

    // The clock is 9 characters in a 12-cell box; its 10th cell (x = 80, y = 144) is padding. The
    // chrome checker starts at the `chrome_mid` role on an even pixel, so the background must be
    // visible there.
    let (value, bank) = canvas.pixel(80, 144);
    assert_eq!(bank, chrome::BANK_CHROME, "the band fill's bank was lost");
    assert_eq!(
        value,
        layout::CHROME_ROLE_CHROME_MID,
        "the text layer's transparent padding did not fall through to the band art"
    );
}

// ---------------------------------------------------------------------------------------------
// 2b PR-(3): the title card (A12) and the scene registry
// ---------------------------------------------------------------------------------------------

/// A synthetic title card: 3 tracks, 9:37 (rounded up to 10 min). Every field is invented for these
/// legs, not read from the baked album, so the card legs prove the same thing whichever album is baked.
fn fixture_card() -> surface::Card<'static> {
    surface::Card {
        title: TITLE_SYNTHETIC,
        artist: "unknown",
        year: 2026,
        n_tracks: 3,
        seconds: 577,
    }
}

#[test]
fn the_scene_registry_is_the_spec_order_filtered_to_what_this_rom_implements() {
    // §5.2's registry is declared once, in `layout_spec.toml`, and generated. This
    // table is the ROM's filtered view; the test is that the filter keeps the
    // declaration's order, so `Select`'s cycle cannot drift from the spec.
    let mut last = None;
    for scene in surface::SceneId::IMPLEMENTED {
        let position = layout::SCENES
            .iter()
            .position(|decl| decl.id == scene.id())
            .unwrap_or_else(|| panic!("{} is implemented but not declared", scene.id()));
        if let Some(previous) = last {
            assert!(
                previous < position,
                "{} is implemented out of the spec's order",
                scene.id()
            );
        }
        last = Some(position);
    }
    // Every declared scene is either implemented or explicitly a later phase's.
    for decl in layout::SCENES.iter() {
        let implemented = surface::SceneId::IMPLEMENTED
            .iter()
            .any(|scene| scene.id() == decl.id);
        assert!(
            implemented || decl.phase == "2b",
            "{} is declared at {} and neither implemented nor a 2b scene",
            decl.id,
            decl.phase
        );
    }
    // The card is non-resident and shares the art scene's image, which is the field
    // that keeps the projection from counting the cover twice (2b PR-(3)).
    let card = layout::SCENES
        .iter()
        .find(|decl| decl.id == "title_card")
        .expect("the spec declares the title card");
    assert!(!card.resident);
    assert_eq!(card.shares_image, "art");
    assert_eq!(card.kind, "composite");
}

#[test]
fn the_card_paints_inside_the_region_and_touches_no_band() {
    let mut writes = surface::Writes::new();
    surface::Surface::paint_card(&mut writes, &fixture_card(), None);
    assert!(!writes.is_empty());
    assert_eq!(writes.dropped(), 0, "the card's batch must fit MAX_WRITES");
    let region_top = surface::REGION_ROW;
    let region_bottom = region_top + layout::REGION.rows;
    for w in writes.as_slice() {
        assert!(
            u32::from(w.y) >= region_top && u32::from(w.y) < region_bottom,
            "card wrote row {} outside the scene region ({}..{})",
            w.y,
            region_top,
            region_bottom
        );
        assert!(
            u32::from(w.x) < layout::SCREEN_COLS,
            "card wrote column {} off screen",
            w.x
        );
        // Every card cell is opaque: never the foreground's transparent page tile.
        assert!(
            !(w.source == surface::Source::Chrome && w.tile == chrome::FILL_PAGE),
            "the card wrote the transparent page tile at ({}, {})",
            w.x,
            w.y
        );
    }
    // The picture's box is painted (a placeholder until ART1 lands in PR-(4)), so the
    // card cannot show the previous scene through its picture.
    let art = &layout::ELEMENTS[surface::CARD_ART.expect("this variant declares the card art")];
    let origin = (art.x / chrome::TILE_PX, art.y / chrome::TILE_PX);
    assert!(
        writes
            .as_slice()
            .iter()
            .any(|w| (u32::from(w.x), u32::from(w.y)) == origin),
        "the card's picture box has no write at its origin"
    );
}

#[test]
fn the_boot_screen_is_the_card_composition_plus_a_prompt_that_fits_and_it_is_out_of_the_ring() {
    // `BOOT` (ALBUM-UI.md §6.1, §7.2; U15, U26). Three claims in one leg, because they are the same
    // claim seen from three sides: the screen the album begins on is the card's composition drawn from
    // spans the spec declares **under its own scene**, it carries one line of fixed text, and the scene
    // registry keeps it out of the `L`/`R` ring.
    //
    // (a) the declaration, read from the generated table rather than repeated here (D9).
    let decl = &layout::SCENES[layout::SCENE_BOOT];
    assert_eq!(
        decl.id, "boot",
        "`SCENE_BOOT` is the first entry of the registry"
    );
    assert_eq!(decl.kind, "composite");
    assert!(!decl.resident);
    assert_eq!(
        decl.shares_image, "art",
        "the boot screen's own tile term is zero: it shares the art scene's image (§6.1)"
    );
    assert_eq!(decl.focus, "none", "it answers no action but `Start`");
    assert!(!decl.cycle, "and the ring skips it");
    assert!(
        !surface::SceneId::Boot.cycles(),
        "the runtime reads that flag rather than carrying its own copy"
    );

    // (b) the spans: declared under the boot scene, not borrowed from the card, so the card painter never
    // has to know a boot screen exists.
    let spans = [
        surface::BOOT_TITLE,
        surface::BOOT_ARTIST,
        surface::BOOT_YEAR,
        surface::BOOT_COUNTS,
        surface::BOOT_ART,
        surface::BOOT_PROMPT,
    ];
    for (i, span) in spans.iter().enumerate() {
        let idx =
            span.unwrap_or_else(|| panic!("this variant declares the boot screen's span {i}"));
        assert_eq!(
            layout::ELEMENTS[idx].scene,
            "boot",
            "the boot span {} is declared under another scene",
            layout::ELEMENTS[idx].id
        );
    }

    // The prompt is fixed text, so a box that cannot hold it is a bug and not a layout choice: the
    // conservative span at the face's maximum advance is what has to hold it, not the mean-advance count.
    let prompt = &layout::ELEMENTS[surface::BOOT_PROMPT.expect("this variant declares the prompt")];
    assert!(
        prompt.max_chars as usize >= surface::BOOT_PROMPT_TEXT.len(),
        "the prompt box holds {} of its {} characters at the face's maximum advance",
        prompt.max_chars,
        surface::BOOT_PROMPT_TEXT.len()
    );
    assert_eq!(prompt.text_rows, 1, "the prompt is one line");

    // (c) the paint.
    let mut boot = surface::Writes::new();
    surface::Surface::paint_boot(&mut boot, &fixture_card(), None);
    assert!(!boot.is_empty());
    assert_eq!(boot.dropped(), 0, "the boot batch must fit MAX_WRITES");
    let region_top = surface::REGION_ROW;
    let region_bottom = region_top + layout::REGION.rows;
    for w in boot.as_slice() {
        assert!(
            u32::from(w.y) >= region_top && u32::from(w.y) < region_bottom,
            "the boot screen wrote row {} outside the scene region",
            w.y
        );
        assert!(
            u32::from(w.x) < layout::SCREEN_COLS,
            "off-screen write at column {}",
            w.x
        );
    }
    let in_prompt = |w: &surface::Write| {
        u32::from(w.x) >= prompt.xt
            && u32::from(w.x) < prompt.xt + prompt.wt
            && u32::from(w.y) >= prompt.yt
            && u32::from(w.y) < prompt.yt + prompt.ht
    };
    assert!(
        boot.as_slice().iter().any(in_prompt),
        "the boot screen painted no cell inside the prompt box"
    );

    // And the two screens are not the same picture: the card paints no prompt, and the boot screen's
    // extra cells are exactly that — so a runtime that painted `title_card` at the prompt would be
    // visibly wrong, which is what makes the scene worth declaring.
    let mut card = surface::Writes::new();
    surface::Surface::paint_card(&mut card, &fixture_card(), None);
    assert!(
        !card.as_slice().iter().any(in_prompt),
        "the title card painted the boot prompt"
    );
    assert!(
        boot.len() > card.len(),
        "the boot screen added no cells over the card: it painted no prompt"
    );
}

#[test]
fn blank_then_card_leaves_every_region_cell_opaque() {
    // `blank` fills the region; the card writes its own cells over it. Together every
    // visible region cell must point at an opaque tile — §5.2's backing rule, checked
    // as the composition the device actually performs rather than as a per-call claim.
    let mut canvas = Canvas::new();
    let mut blank = surface::Writes::new();
    surface::Surface::paint_blank(&mut blank);
    canvas.apply(&blank);
    let mut card = surface::Writes::new();
    surface::Surface::paint_card(&mut card, &fixture_card(), None);
    canvas.apply(&card);
    for y in surface::REGION_ROW..surface::REGION_ROW + layout::REGION.rows {
        for x in 0..layout::REGION.cols {
            let cell = canvas.grid[y as usize][x as usize]
                .unwrap_or_else(|| panic!("region cell ({x}, {y}) is untouched"));
            assert!(
                cell.tile != chrome::FILL_PAGE || cell.source != surface::Source::Chrome,
                "region cell ({x}, {y}) is the transparent page tile after blank+card"
            );
        }
    }
}

#[test]
fn every_card_string_fits_the_box_that_variant_declares() {
    // The card's spans are elided like every other line (§5.5), so an over-long album
    // title is *renderable* rather than a refusal. What the gate checks is the next
    // thing: that the fixture's own strings are not silently cut, because a metadata
    // line that reads `Bioluminescen...` is a card nobody would ship.
    let card = fixture_card();
    let spans: [(Option<usize>, &str); 3] = [
        (surface::CARD_TITLE, card.title),
        (surface::CARD_ARTIST, card.artist),
        (surface::CARD_YEAR, "2026"),
    ];
    for (element, text) in spans {
        let element = element.expect("this variant declares every card span");
        let e = &layout::ELEMENTS[element];
        let cols = (e.w / chrome::TILE_PX) as usize;
        let line = surface::line_for(text, cols);
        assert!(
            !line.cut(),
            "{text:?} is elided in a {cols}-cell card box; the fixture chose too long a string"
        );
        assert!(line.chars() <= cols);
    }
    // The counts line the ROM assembles for this fixture: 3 tracks, 9:37 rounded up.
    let counts = "3 TRACKS - 10 MIN";
    let element = surface::CARD_COUNTS.expect("this variant declares the counts span");
    let e = &layout::ELEMENTS[element];
    let cols = (e.w / chrome::TILE_PX) as usize;
    assert!(
        !surface::line_for(counts, cols).cut(),
        "{counts:?} is elided in a {cols}-cell card box"
    );
}

// ---------------------------------------------------------------------------------------------
// 2b PR-(4b): a scene backs its rectangle, so the previous scene cannot show through
// ---------------------------------------------------------------------------------------------

/// The card's own boxes, in cells: the picture and the four spans. Everything else in the
/// region must be the flat backing after a scene switch.
fn card_boxes_in_cells() -> [(u32, u32, u32, u32); 5] {
    let mut boxes = [(0u32, 0u32, 0u32, 0u32); 5];
    for (slot, element) in [
        (0, surface::CARD_ART),
        (1, surface::CARD_TITLE),
        (2, surface::CARD_ARTIST),
        (3, surface::CARD_YEAR),
        (4, surface::CARD_COUNTS),
    ] {
        let e = &layout::ELEMENTS[element.expect("this variant declares every card element")];
        boxes[slot] = (
            e.x / chrome::TILE_PX,
            e.y / chrome::TILE_PX,
            e.w / chrome::TILE_PX,
            e.h / chrome::TILE_PX,
        );
    }
    boxes
}

fn inside_any(boxes: &[(u32, u32, u32, u32)], x: u32, y: u32) -> bool {
    boxes
        .iter()
        .any(|&(bx, by, bw, bh)| x >= bx && x < bx + bw && y >= by && y < by + bh)
}

#[test]
fn the_card_backs_the_region_so_the_art_scene_cannot_show_through_it() {
    if !assets::HAS_ART {
        return;
    }
    use album_player::assets;
    let art = gba_art::art1::parse(assets::ART1).expect("the bake's ART1 parses");
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();
    // Enter from the art scene, exactly as Select does, then the card.
    surface::Surface::paint_art(&mut writes, &art, 3);
    canvas.apply(&writes);
    surface::Surface::paint_blank(&mut writes);
    canvas.apply(&writes);
    surface::Surface::paint_card(&mut writes, &fixture_card(), Some((&art, 3)));
    canvas.apply(&writes);
    let card = card_boxes_in_cells();
    for y in surface::REGION_ROW..surface::REGION_ROW + layout::REGION.rows {
        for x in 0..layout::REGION.cols {
            if inside_any(&card, x, y) {
                continue;
            }
            let cell = canvas.grid[y as usize][x as usize]
                .unwrap_or_else(|| panic!("region cell ({x}, {y}) is untouched"));
            assert_eq!(
                cell.tile,
                chrome::FILL_SCENE,
                "card cell ({x}, {y}) is not the region backing — the art scene is showing through"
            );
        }
    }
}

#[test]
fn the_art_scene_backs_the_region_so_the_card_cannot_show_through_it() {
    if !assets::HAS_ART {
        return;
    }
    use album_player::assets;
    let art = gba_art::art1::parse(assets::ART1).expect("the bake's ART1 parses");
    let mut canvas = Canvas::new();
    let mut writes = surface::Writes::new();
    // Enter from the card, then art.
    surface::Surface::paint_card(&mut writes, &fixture_card(), Some((&art, 3)));
    canvas.apply(&writes);
    surface::Surface::paint_blank(&mut writes);
    canvas.apply(&writes);
    surface::Surface::paint_art(&mut writes, &art, 3);
    canvas.apply(&writes);
    let side = art.tile_cols;
    let x0 = (layout::REGION.cols - side) / 2;
    let y0 = surface::REGION_ROW + (layout::REGION.rows - side) / 2;
    for y in surface::REGION_ROW..surface::REGION_ROW + layout::REGION.rows {
        for x in 0..layout::REGION.cols {
            if x >= x0 && x < x0 + side && y >= y0 && y < y0 + side {
                continue;
            }
            let cell = canvas.grid[y as usize][x as usize]
                .unwrap_or_else(|| panic!("region cell ({x}, {y}) is untouched"));
            assert_eq!(
                cell.tile,
                chrome::FILL_SCENE,
                "art cell ({x}, {y}) is not the region backing — the card's text is showing through"
            );
        }
    }
}

/// **The list scene paints its whole window, inside the region, and marks it by kind.**
///
/// The painter is the scene's own (`ui::scene::list::paint`, the 2026-12-05 review's fourth point), and
/// this leg is the witness that the drawer it asks for is enough: every one of
/// `LIST_WINDOW x cols x 2` cells is written (480 at this variant), no cell leaves the region, and each
/// kind of mark appears **where the list says its column is** — the column from the list's layout rule,
/// the glyph from the drawer's mark table. Neither is a character or a number this file repeats: the
/// leg this replaces asserted `b'>'` at column 0, which is exactly the coupling the review asked to
/// remove.
#[test]
fn the_list_scene_paints_its_window_and_marks_it_by_kind() {
    let mut titles = [""; surface::LIST_WINDOW];
    for (i, title) in ["zero", "one", "two"].iter().enumerate() {
        titles[i] = title;
    }
    // Window-local marks: the cursor on row 1, the playing track on row 2.
    let window = list::Window {
        titles,
        marks: list::Marks {
            focus: Some(1),
            current: Some(2),
        },
    };
    let mut writes = surface::Writes::new();
    list::paint(&mut writes, &window);
    let e = &layout::ELEMENTS[surface::LIST];
    let cols = (e.w / chrome::TILE_PX) as usize;
    assert_eq!(
        writes.len(),
        surface::LIST_WINDOW * cols * glyphs::TILE_ROWS_PER_LINE,
        "the list did not paint its whole window"
    );
    assert_eq!(writes.dropped(), 0, "the list's batch overflowed");
    let region_top = surface::REGION_ROW as usize;
    for w in writes.as_slice() {
        assert!(
            usize::from(w.y) >= region_top
                && usize::from(w.y) < region_top + layout::REGION.rows as usize,
            "list wrote row {} outside the scene region",
            w.y
        );
        assert!(
            usize::from(w.x) < layout::SCREEN_COLS as usize,
            "list wrote column {} off screen",
            w.x
        );
    }
    let cell = |column: usize, row: usize| -> surface::Write {
        writes
            .as_slice()
            .iter()
            .find(|w| {
                usize::from(w.x) == column
                    && usize::from(w.y) == region_top + row * glyphs::TILE_ROWS_PER_LINE
            })
            .copied()
            .expect("every list cell is written")
    };
    // Two kinds of mark take **different** columns, or one would overwrite the other. That is the
    // list's layout, and the list is where it is read from.
    let focus_col = list::mark_column(surface::Mark::Focus);
    let current_col = list::mark_column(surface::Mark::Current);
    assert_ne!(
        focus_col, current_col,
        "the cursor and the playing mark share a column"
    );
    // Each kind is on its own row and nowhere else in that column. The titles are test bytes that
    // collide with no mark, so a marker appearing on another row would be the drawing, not a title
    // character.
    for byte in surface::Mark::ALL.iter().map(|m| m.byte()) {
        for t in titles {
            assert!(
                !t.as_bytes().contains(&byte),
                "the test titles collide with a mark byte"
            );
        }
    }
    for (kind, row) in [
        (surface::Mark::Focus, 1usize),
        (surface::Mark::Current, 2usize),
    ] {
        let column = list::mark_column(kind);
        assert_eq!(
            cell(column, row).source,
            surface::Source::Glyph,
            "the {kind:?} marker is not a glyph (U10: a marker, not a hue inversion)"
        );
        for other in 0..surface::LIST_WINDOW {
            if other == row {
                continue;
            }
            assert_eq!(
                cell(column, other).source,
                surface::Source::Chrome,
                "the {kind:?} marker is drawn on row {other} as well"
            );
        }
    }
    // The title is drawn as well as the marks: its first cell, after the marker area, is a glyph.
    assert_eq!(
        cell(current_col + 1, 2).source,
        surface::Source::Glyph,
        "the title cell is not a glyph"
    );
}

/// **A marked row owns the whole marker area, and the title keeps the rest of the row.**
///
/// The list reserves [`list::MARK_COLUMNS`] cells for markers, so a row is not re-flowed when it gains
/// one — and the marker area is not one column wide: the cursor and the playing mark have to be able
/// to sit on the same row. The leg names the relationship (`the title begins where the marker area
/// ends`) rather than the numbers.
#[test]
fn a_marked_row_owns_the_whole_marker_area_and_its_title_keeps_the_rest() {
    let e = &layout::ELEMENTS[surface::LIST];
    let cols = (e.w / chrome::TILE_PX) as usize;
    let region_top = surface::REGION_ROW as usize;
    // The test title avoids every mark byte, so a match at a title column can only be the drawing.
    let title = "01234567890123456789012345";
    for byte in surface::Mark::ALL.iter().map(|m| m.byte()) {
        assert!(
            !title.as_bytes().contains(&byte),
            "the test title contains a mark byte"
        );
    }
    let last_mark_col = surface::Mark::ALL
        .iter()
        .map(|m| list::mark_column(*m))
        .max()
        .expect("the drawer declares marks");
    assert_eq!(
        last_mark_col + 1,
        list::MARK_COLUMNS,
        "the title does not begin where the marker area ends"
    );

    let paint_row = |marks: list::Marks| {
        let mut titles = [""; surface::LIST_WINDOW];
        titles[0] = title;
        let mut writes = surface::Writes::new();
        list::paint(&mut writes, &list::Window { titles, marks });
        writes
    };
    let at = |writes: &surface::Writes, column: usize| -> surface::Write {
        writes
            .as_slice()
            .iter()
            .find(|w| usize::from(w.x) == column && usize::from(w.y) == region_top)
            .copied()
            .expect("the whole row is written")
    };

    // (a) With no marks the row draws nothing in the marker area, and the title begins at
    // `MARK_COLUMNS`: every cell before it is the fill, and the next two are glyphs.
    let plain = paint_row(list::Marks::none());
    for column in 0..list::MARK_COLUMNS {
        assert_eq!(
            at(&plain, column).source,
            surface::Source::Chrome,
            "an unmarked row drew something in the marker area"
        );
    }
    for column in list::MARK_COLUMNS..list::MARK_COLUMNS + 2 {
        assert!(
            column < cols,
            "the marker area would leave the declared window"
        );
        assert_eq!(
            at(&plain, column).source,
            surface::Source::Glyph,
            "the title does not begin where the marker area ends"
        );
    }

    // (b) A cursor mark on the same title occupies its own column and does **not** shift the title:
    // every mark column is inside the reserved area, so the title's cells are identical with and
    // without the mark.
    let marked = paint_row(list::Marks {
        focus: Some(0),
        current: None,
    });
    let focus_col = list::mark_column(surface::Mark::Focus);
    assert_eq!(
        at(&marked, focus_col).source,
        surface::Source::Glyph,
        "the cursor mark was not drawn"
    );
    for column in list::MARK_COLUMNS..cols {
        assert_eq!(
            at(&marked, column).tile,
            at(&plain, column).tile,
            "the mark at column {focus_col} shifted the title at column {column}"
        );
    }
}

/// **A mark exists only inside the window, and the window's mapping is one function per side.**
///
/// [`list::Marks::at`] takes the model's **absolute** rows (its cursor, the playing track) plus the
/// model's scroll, and yields window-local rows; [`list::track_at`] is the same mapping read from the
/// other side, which is how the shell names titles. A mark scrolled out of the window is **absent**,
/// not clamped to its edge: a `*` pinned to the bottom row would say the wrong track is playing, which
/// is the class of bug the shell's old inline `- scroll` arithmetic could hide.
#[test]
fn a_mark_scrolled_out_of_the_window_is_absent_not_pinned_to_its_edge() {
    let rows = surface::LIST_WINDOW;
    // Inside the window, at both of its edges: window-local, exactly.
    let m = list::Marks::at(4, Some(4 + rows - 1), Some(4));
    assert_eq!(
        m.focus,
        Some(rows - 1),
        "the first row past the scroll is the last"
    );
    assert_eq!(m.current, Some(0), "the scroll's own row is window row 0");
    // One row above the window: absent.
    assert_eq!(list::Marks::at(4, Some(3), Some(4)).focus, None);
    // One row below it: absent.
    assert_eq!(list::Marks::at(4, Some(4 + rows), Some(4)).focus, None);
    // The mapping the titles use is the same one, in the other direction.
    assert_eq!(list::track_at(4, 0), 4);
    assert_eq!(list::track_at(4, rows - 1), 4 + rows - 1);

    // And the paint agrees: a window whose rows are all out of range carries no marker anywhere.
    let mut writes = surface::Writes::new();
    list::paint(
        &mut writes,
        &list::Window {
            titles: [""; surface::LIST_WINDOW],
            marks: list::Marks::at(9, Some(2), Some(20)),
        },
    );
    let region_top = surface::REGION_ROW as usize;
    for kind in surface::Mark::ALL {
        let column = list::mark_column(kind);
        for row in 0..rows {
            let w = writes
                .as_slice()
                .iter()
                .find(|w| {
                    usize::from(w.x) == column
                        && usize::from(w.y) == region_top + row * glyphs::TILE_ROWS_PER_LINE
                })
                .copied()
                .expect("the whole window is written");
            assert_eq!(
                w.source,
                surface::Source::Chrome,
                "a {kind:?} mark was drawn outside its window"
            );
        }
    }
}

/// **A text row puts a mark where the view asks, and only the drawer names what it looks like.**
///
/// The drawer half of the review's third and fourth points: `surface::TextRow` takes a row of a
/// declared element, an indent, a string and marks **by meaning**, so a view never supplies a marker
/// character and never counts cells. This leg asserts the two things that makes safe: a mark wins its
/// column against a character, and a mark's glyph is the drawer's own character for that meaning — so
/// the mapping exists in one place, and a marker that becomes a sprite or a BG-paint later changes the
/// drawer and not the list.
#[test]
fn a_text_row_places_a_mark_where_the_view_asks_and_only_the_drawer_names_its_glyph() {
    let e = &layout::ELEMENTS[surface::LIST];
    let cols = (e.w / chrome::TILE_PX) as usize;
    let region_top = surface::REGION_ROW as usize;
    let row = surface::TextRow::line(surface::LIST, 0);

    // A mark at a column of the view's choosing, over a row of text.
    let mut marked = surface::Writes::new();
    row.draw(
        &mut marked,
        1,
        "abcdefgh",
        [Some(surface::MarkAt {
            col: 0,
            mark: surface::Mark::Current,
        })],
    );
    assert_eq!(marked.dropped(), 0, "one declared row does not fit a batch");
    assert_eq!(
        marked.len(),
        cols * glyphs::TILE_ROWS_PER_LINE,
        "a row of a text window is not its whole width"
    );
    let at = |writes: &surface::Writes, column: usize| -> surface::Write {
        writes
            .as_slice()
            .iter()
            .find(|w| usize::from(w.x) == column && usize::from(w.y) == region_top)
            .copied()
            .expect("every cell of the row is written")
    };
    assert_eq!(
        at(&marked, 0).source,
        surface::Source::Glyph,
        "the mark at column 0 was not drawn"
    );
    assert_eq!(
        at(&marked, 1).source,
        surface::Source::Glyph,
        "the text at the indent was not drawn"
    );
    assert_eq!(
        at(&marked, cols - 1).source,
        surface::Source::Chrome,
        "a row of a text window drew past its declared width"
    );

    // The same character drawn **as text** produces the same cells: `Mark::byte` is the one mapping
    // from a meaning to a glyph, and a view that asks for `Mark::Current` gets that glyph and no
    // other. Compare every tile row of the cell, not just the first.
    let byte = [surface::Mark::Current.byte()];
    let as_text = core::str::from_utf8(&byte).expect("a mark byte is ASCII");
    let mut plain = surface::Writes::new();
    row.draw(&mut plain, 0, as_text, []);
    for tile_row in 0..glyphs::TILE_ROWS_PER_LINE {
        let find = |writes: &surface::Writes| {
            writes
                .as_slice()
                .iter()
                .find(|w| usize::from(w.x) == 0 && usize::from(w.y) == region_top + tile_row)
                .copied()
                .expect("both tile rows are written")
        };
        let (mark, text) = (find(&marked), find(&plain));
        assert_eq!(
            (mark.tile, mark.bank, mark.source),
            (text.tile, text.bank, text.source),
            "the mark in tile row {tile_row} is not what the drawer draws for its byte"
        );
    }
}

/// **The list window is the declared `text_rows`, and every declared text window fits one `Writes`
/// batch.** Both are compile-time facts (`surface::LIST_WINDOW` is read off the element;
/// `surface::text_windows_fit_one_batch` is a `const assert`), and this leg reads them where a reviewer
/// can see them. The batch claim used to be about the list alone; it is now about **any** declared
/// `text` element, because a scene paints its whole rectangle and a window that outgrew the batch would
/// silently drop cells — `Writes::push` reports an overflow, and a list missing its bottom rows is not
/// something a person should discover on hardware.
#[test]
fn the_list_window_is_the_declared_text_rows_and_fits_one_batch() {
    let e = &layout::ELEMENTS[surface::LIST];
    assert_eq!(
        surface::LIST_WINDOW as u32,
        e.text_rows,
        "LIST_WINDOW is not the element's declared text_rows"
    );
    let mut i = 0;
    while i < layout::ELEMENTS.len() {
        let e = &layout::ELEMENTS[i];
        if e.kind != "text" {
            i += 1;
            continue;
        }
        let cells = e.text_rows as usize * e.wt as usize * glyphs::TILE_ROWS_PER_LINE;
        assert!(
            cells <= surface::MAX_WRITES,
            "{}'s whole repaint is {cells} cells and does not fit one batch",
            e.id
        );
        i += 1;
    }
}

// ---------------------------------------------------------------------------------------------
// CHROME-OBJ's index plan (§11's note (5), ruling 4b, 2026-12-09).
//
// Ruling 4 derived the chrome's OBJ reservation; 4b says what a renderer may do with it: an
// element's cells are numbered from that element's own box, items take their entries in the declared
// item order, and the entry a cell owns is decided by the layout — never by a renderer's iteration.
// `layout.rs` asserts the plan and the derived count come from one walk; the legs below hold that
// plan against the boxes and the tables it is derived from, through the same mapping the ROM's
// presentation module will call (`surface::obj_entry`, `obj_entry_for_item`, `obj_tile_for_*`).
//
// Nothing here draws: the chrome still composites on BG. What is settled before the move is the
// numbering, because the two ways it goes wrong are invisible until a person looks at a screen: a
// renderer that indexes off the end of a range shows nothing, and one that numbers cells in an order
// the count was not taken in shows the clock's digits on the bar.
// ---------------------------------------------------------------------------------------------

/// **Every cell the layout says moves owns exactly one OAM entry, and every entry the plan claims is
/// owned.** The plan's totality and its disjointness are one walk: enumerate the legal cells of every
/// hot element plus every declared item, and the set of entries they answer must be exactly the
/// `OBJ_CHROME_ENTRIES` the reservation counted — each appearing once, each inside the range its own
/// element was handed. The per-element range check is the part a count cannot make: a renderer that
/// numbered entries in a different order would total the same and draw the clock's digits on the bar.
#[test]
fn the_obj_plan_hands_every_cell_the_layout_says_moves_its_own_entry() {
    let mut seen = vec![false; layout::OBJ_ENTRY_LIMIT as usize];
    let mut cells = 0usize;
    for (index, e) in layout::ELEMENTS.iter().enumerate() {
        if e.obj_entry_start == layout::OBJ_ENTRY_NONE {
            continue;
        }
        let end = e.obj_entry_start + e.obj_entry_rows * e.obj_entry_row_stride;
        for row in 0..e.obj_entry_rows {
            for column in 0..e.wt {
                for part in 0..e.obj_entry_per_glyph {
                    let entry = surface::obj_entry(index, row, column, part).unwrap_or_else(|| {
                        panic!("{}.row{row}.col{column}.part{part} owns no OAM entry", e.id)
                    });
                    assert!(
                        (e.obj_entry_start..end).contains(&u32::from(entry)),
                        "{}'s cell ({row},{column},{part}) owns entry {entry}, outside its own range [{}..{})",
                        e.id,
                        e.obj_entry_start,
                        end
                    );
                    assert!(!seen[entry as usize], "OAM entry {entry} is owned twice");
                    seen[entry as usize] = true;
                    cells += 1;
                }
            }
        }
    }
    assert_eq!(
        cells,
        layout::OBJ_CHROME_ENTRIES as usize - layout::ITEM_SLOTS.len(),
        "the elements' cells are not the entry count minus the items"
    );
    for slot in 0..layout::ITEM_SLOTS.len() {
        let entry = surface::obj_entry_for_item(slot)
            .unwrap_or_else(|| panic!("item {} owns no OAM entry", layout::ITEM_SLOTS[slot].id));
        assert!(
            (layout::OBJ_ENTRY_LIMIT - layout::ITEM_SLOTS.len() as u32..layout::OBJ_ENTRY_LIMIT)
                .contains(&u32::from(entry)),
            "item {}'s entry {entry} is not in the block the plan gives items",
            layout::ITEM_SLOTS[slot].id
        );
        assert!(!seen[entry as usize], "OAM entry {entry} is owned twice");
        seen[entry as usize] = true;
    }
    assert_eq!(
        seen.iter()
            .skip(layout::OBJ_ENTRY_FIRST as usize)
            .filter(|owned| **owned)
            .count(),
        layout::OBJ_CHROME_ENTRIES as usize,
        "the entries the plan hands out are not the entries the reservation counted"
    );
}

/// **Nothing outside a hot box owns an entry.** One row, column or part past a declared box is not
/// part of that box, and an element outside an always-shown band — plus an art container like
/// `keyart`, which has a declared box and was already excluded from the count — owns nothing at all.
/// The reason to hold this: a renderer that walks a scene element's rectangle as though it were chrome
/// reads `None` here, and on hardware the same mistake is a sprite where a scene is showing, which no
/// snapshot of the chrome would catch.
#[test]
fn nothing_outside_a_hot_box_owns_an_obj_entry() {
    for (index, e) in layout::ELEMENTS.iter().enumerate() {
        assert_eq!(
            surface::obj_entry(index, e.obj_entry_rows, 0, 0),
            None,
            "{}'s row range is wider than its own box",
            e.id
        );
        assert_eq!(
            surface::obj_entry(index, 0, e.wt, 0),
            None,
            "{}'s column range is wider than its own box",
            e.id
        );
        assert_eq!(
            surface::obj_entry(index, 0, 0, e.obj_entry_per_glyph),
            None,
            "{}'s object range is deeper than its pitch allows",
            e.id
        );
        if e.obj_entry_start == layout::OBJ_ENTRY_NONE {
            for row in 0..6 {
                for column in 0..40 {
                    for part in 0..4 {
                        assert_eq!(
                            surface::obj_entry(index, row, column, part),
                            None,
                            "{} is not in the hot set but owns an entry",
                            e.id
                        );
                    }
                }
            }
        }
    }
    if let Some(index) = layout::ELEMENTS
        .iter()
        .position(|e| e.id == "keyart" && e.kind == "art")
    {
        // The count excluded it because a scene element's pixels move with the scene; the plan must
        // say the same thing, or a renderer would happily put the keyart in OAM and pay for a
        // scene change in object memory.
        assert_eq!(surface::obj_entry(index, 0, 0, 0), None);
    }
}

/// **An element's object heights add up to its declared pitch, and its rows to its box.** The entry
/// plan says how many objects a glyph row is made of; this says how tall each of them is, by the same
/// arithmetic the reservation counted: a row `rows_per_glyph` tile rows tall is that many objects of
/// 8 px, or ⌈rows/2⌉ of 16 px. Asserting the heights *sum to the pitch* is what keeps the two apart:
/// a plan whose objects are one row short would still fit in the entry budget and print the chrome
/// with the bottom row of every glyph missing.
#[test]
fn an_elements_object_heights_add_up_to_its_declared_pitch() {
    for e in layout::ELEMENTS.iter() {
        if e.obj_entry_start == layout::OBJ_ENTRY_NONE {
            continue;
        }
        let mut total = 0u32;
        for part in 0..e.obj_entry_per_glyph {
            let height = surface::obj_object_height_px(e.obj_rows_per_glyph, part);
            assert!(
                height == layout::TILE_PX || height == 2 * layout::TILE_PX,
                "{}'s object {part} is {height} px tall: an OBJ shape is one or two tile rows",
                e.id
            );
            total += height;
        }
        let pitch = if e.row_px > 0 {
            e.row_px
        } else {
            layout::TILE_PX
        };
        assert_eq!(
            total, pitch,
            "{}'s objects do not cover its declared pitch ({total} px against {pitch})",
            e.id
        );
        assert_eq!(
            e.obj_entry_rows * e.obj_rows_per_glyph * layout::TILE_PX,
            e.h,
            "{}'s object rows do not cover its own box",
            e.id
        );
    }
}

/// **Every OBJ tile the plan reserves is a copy of a table that exists.** A glyph, an icon and a bar
/// pattern are each named by the function the BG path already uses — `glyphs::tile_for`,
/// `chrome::icon_for_slot` / `transport_icon`, `chrome::bar_tile` — and the plan's job is only to
/// move that index into OBJ tile memory. So the mapping must be defined for every index those
/// functions can return, land inside the block reserved for that kind, and be undefined outside the
/// runs: the page fill has no OBJ tile, and a glyph index past the atlas has no OBJ tile.
#[test]
fn every_obj_tile_the_plan_reserves_comes_from_a_table_that_exists() {
    let chrome_draws_text = layout::ELEMENTS
        .iter()
        .any(|e| e.obj_entry_start != layout::OBJ_ENTRY_NONE && e.kind == "text");
    if chrome_draws_text {
        // The chrome names the face, so the glyph block is the whole atlas and the atlas upload is
        // exactly what the plan reserved — the one place that fact is checked in either language.
        assert_eq!(
            layout::OBJ_GLYPH_TILES as usize,
            glyphs::ATLAS_TILES,
            "the reserved glyph block is not the declared face's atlas"
        );
        let mut mapped = 0usize;
        for code in u32::from(glyphs::FIRST_GLYPH)..=u32::from(glyphs::LAST_GLYPH) {
            let Some(ch) = char::from_u32(code) else {
                continue;
            };
            for row in 0..glyphs::TILE_ROWS_PER_LINE {
                match glyphs::tile_for(char::from(ch), row) {
                    // A blank glyph draws nothing on either path, so it owns no OBJ tile either.
                    None | Some(glyphs::BLANK_TILE) => continue,
                    Some(atlas) => {
                        let obj = surface::obj_tile_for_glyph(atlas)
                            .unwrap_or_else(|| panic!("atlas tile {atlas} has no OBJ tile"));
                        assert!(
                            u32::from(obj) - layout::OBJ_GLYPH_BASE < layout::OBJ_GLYPH_TILES,
                            "atlas tile {atlas} maps to OBJ tile {obj}, outside the glyph block"
                        );
                        mapped += 1;
                    }
                }
            }
        }
        assert!(mapped > 0, "the atlas named no tile at all");
    } else {
        assert_eq!(
            layout::OBJ_GLYPH_TILES,
            0,
            "a chrome with no text reserved a glyph block"
        );
    }

    let mut icons = 0u32;
    for slot in layout::ITEM_SLOTS.iter() {
        for tile in [
            chrome::icon_for_slot(slot.id),
            Some(chrome::transport_icon(true)),
            Some(chrome::transport_icon(false)),
        ]
        .into_iter()
        .flatten()
        {
            let obj = surface::obj_tile_for_icon(tile)
                .unwrap_or_else(|| panic!("item {}'s tile {tile} has no OBJ tile", slot.id));
            assert!(
                u32::from(obj) - layout::OBJ_ICON_BASE < layout::OBJ_ICON_TILES,
                "icon tile {tile} maps to OBJ tile {obj}, outside the item-drawing block"
            );
            icons += 1;
        }
    }
    assert_eq!(
        icons,
        3 * layout::ITEM_SLOTS.len() as u32,
        "an item's drawings are not all inside the block"
    );

    for filled in 0..=8u32 {
        let tile = chrome::bar_tile(filled);
        let obj = surface::obj_tile_for_bar(tile)
            .unwrap_or_else(|| panic!("the {filled} px bar pattern has no OBJ tile"));
        assert!(
            u32::from(obj) - layout::OBJ_BAR_BASE < layout::OBJ_BAR_TILES,
            "bar pattern {tile} maps to OBJ tile {obj}, outside the pattern block"
        );
    }

    // And the undefined cases: the fills are BG-only art, and an index off the end of a table is not
    // silently reinterpreted as a tile at the top of the next block.
    assert_eq!(surface::obj_tile_for_icon(chrome::FILL_PAGE), None);
    assert_eq!(surface::obj_tile_for_bar(chrome::FILL_CHROME), None);
    assert_eq!(surface::obj_tile_for_glyph(u16::MAX), None);
}

/// **The app's atlas sits at the top of OBJ tile memory, where the loader does not reach.** agb's
/// sprite allocator bumps upward from address zero of the tile area, and the focus ring's tiles are
/// allocated there; the chrome's copy is placed from the other end. The two claims are that the atlas
/// is the top of the pool, that the blocks inside it are contiguous and in one order, and that the
/// ring's tiles plus the chrome's still fit — a load-time collision checked by arithmetic rather than
/// by a picture that happens to look right.
#[test]
fn the_obj_atlas_is_the_top_of_the_pool_and_cannot_meet_the_loader() {
    assert_eq!(
        layout::OBJ_TILE_BASE + layout::OBJ_CHROME_TILES,
        layout::OBJ_TILES_BUDGET,
        "the chrome's atlas is not the top of OBJ tile memory"
    );
    assert!(
        layout::OBJ_TILE_BASE >= layout::OBJ_FOCUS_TILES,
        "the chrome's atlas starts inside the tiles the focus ring allocates"
    );
    assert!(
        layout::OBJ_GLYPH_BASE + layout::OBJ_GLYPH_TILES <= layout::OBJ_ICON_BASE,
        "the glyph block and the item-drawing block overlap"
    );
    assert!(
        layout::OBJ_ICON_BASE + layout::OBJ_ICON_TILES <= layout::OBJ_BAR_BASE,
        "the item-drawing block and the bar pattern block overlap"
    );
    assert_eq!(
        layout::OBJ_BAR_BASE + layout::OBJ_BAR_TILES,
        layout::OBJ_TILE_BASE + layout::OBJ_CHROME_TILES,
        "the blocks do not add up to the reservation"
    );
    assert!(
        layout::OBJ_CHROME_ENTRIES + layout::OBJ_FOCUS_ENTRIES <= layout::OBJ_ENTRIES_BUDGET,
        "the chrome's entries plus the ring's exceed the OAM budget"
    );
    // Every mapped tile is inside the atlas, so a renderer can never write below the base into the
    // region the loader owns.
    for tile in [
        surface::obj_tile_for_glyph(0),
        surface::obj_tile_for_icon(chrome::ICON_PLAY),
        surface::obj_tile_for_bar(chrome::BAR_FIRST),
    ]
    .into_iter()
    .flatten()
    {
        assert!(
            u32::from(tile) >= layout::OBJ_TILE_BASE,
            "OBJ tile {tile} is below the atlas base {}",
            layout::OBJ_TILE_BASE
        );
    }
}

/// **The chrome's OBJ palette bank is the top of OBJ palette memory, and one bank is exactly
/// what the chrome needs.** Palette memory is allocated the same way tile memory is — agb takes the
/// first free bank scanning upward, and the focus indicator's palette is one it allocates from the
/// ring's own `.aseprite` — so the app's bank is placed from the other end, and `surface::
/// obj_palette_bank()` is the only place it may be named.
///
/// The second half of the leg is the reason `obj_chrome_banks` is a ceiling and not a knob: one
/// 4bpp bank holds 16 colours, the chrome's three blocks are verbatim copies of BG bytes whose
/// indexes are the single `[chrome_palette]` role table, and that table cannot exceed 16 roles. So
/// the OBJ side needs one bank, and the table it copies is one table — the two BG aliases being
/// equal is what makes that true, not a coincidence of two files agreeing.
#[test]
fn the_obj_plan_takes_its_palette_bank_from_the_top_of_obj_palette_memory() {
    assert_eq!(
        u32::from(surface::obj_palette_bank()),
        layout::OBJ_BANK_BASE,
        "the bank the surface names is not the bank the plan derived"
    );
    assert_eq!(
        layout::OBJ_BANK_BASE + layout::OBJ_CHROME_BANKS,
        layout::OBJ_BANKS_BUDGET,
        "the chrome's OBJ palette bank is not the top of OBJ palette memory"
    );
    assert!(
        layout::OBJ_BANK_BASE >= layout::OBJ_FOCUS_BANKS,
        "the chrome's bank starts inside the banks the focus ring's allocator owns"
    );
    assert_eq!(
        layout::OBJ_BANKS_NEEDED,
        1,
        "the chrome's palette no longer fits one bank — the bank count stopped being arithmetic"
    );
    assert!(
        layout::OBJ_BANKS_NEEDED <= layout::OBJ_CHROME_BANKS,
        "the chrome needs {} OBJ palette banks and the variant declares {}",
        layout::OBJ_BANKS_NEEDED,
        layout::OBJ_CHROME_BANKS
    );
    // The premise the bank count is derived from: one 4bpp bank addresses `OBJ_PALETTE_ENTRIES`
    // colours, and the chrome's whole index space is the role table.
    assert!(
        layout::CHROME_PALETTE_ROLES.len() as u32
            <= layout::OBJ_PALETTE_ENTRIES * layout::OBJ_BANKS_NEEDED,
        "{} chrome roles do not fit {} OBJ palette bank(s) of {} entries",
        layout::CHROME_PALETTE_ROLES.len(),
        layout::OBJ_BANKS_NEEDED,
        layout::OBJ_PALETTE_ENTRIES
    );
    // …and that table is one table: the OBJ bank would carry exactly what the BG banks already
    // carry. If these ever differ, the chrome's objects index a different palette from its text,
    // and `OBJ_BANKS_NEEDED` is no longer the right answer.
    assert_eq!(chrome::PALETTE_TEXT, chrome::PALETTE_CHROME);
    assert_eq!(chrome::PALETTE_TEXT, layout::CHROME_PALETTE);
}

// ---------------------------------------------------------------------------------------------
// CHROME-OBJ (§5.7, §11 note (5)): the presentation module. The legs above hold the *plan* (which
// entry a cell owns, which OBJ tile a glyph is); these hold the module that consumes it — every write
// a chrome update makes lands on its entry, the entry's attributes draw what the BG cell drew, and the
// composite through the OBJ path is the composite through the map.
// ---------------------------------------------------------------------------------------------

use album_player::chrome_obj::{self, ObjShadow, Route};
use album_player::preview;

/// A batch's writes in a batch of their own (`Writes` is not `Clone`: the ROM never copies one).
fn copy(writes: &surface::Writes) -> surface::Writes {
    let mut out = surface::Writes::new();
    for w in writes.as_slice() {
        assert!(out.push(*w));
    }
    out
}

/// The OBJ legs' two titles. They are **synthetic input** to the title renderer, invented for these
/// legs: they name no track of any album, and nothing here reads the baked album, so a different album
/// changes neither the titles nor what the legs prove. What the legs need is a shape, not a name:
///
/// * `TITLE_FILLS_BOX` draws a glyph in **every** column of the title box, the last included, so the
///   last column's object is shown;
/// * `TITLE_SHORT` is shorter, so the columns it leaves blank must **hide** their objects.
///
/// `fixture_titles` asserts both shapes against the declared title box, so a layout that widens the
/// box fails here by name instead of quietly weakening the legs that use them.
const TITLE_FILLS_BOX: &str = "Synthetic long title";
const TITLE_SHORT: &str = "Short";

/// The title box's width in cells, with the two synthetic titles held to the shapes the legs need.
fn fixture_titles() -> u32 {
    let title = surface::TITLE.expect("the product variant declares a title");
    let columns = layout::ELEMENTS[title].w / chrome::TILE_PX;
    assert_eq!(
        TITLE_FILLS_BOX.chars().count() as u32,
        columns,
        "TITLE_FILLS_BOX must be exactly as many characters as the title box has columns"
    );
    assert!(
        (TITLE_SHORT.chars().count() as u32) < columns,
        "TITLE_SHORT must leave columns of the title box blank"
    );
    columns
}

/// The chrome batches one run makes, in order: the boot icons, the boot frame, a second in, a minute
/// in and paused, a track change to a shorter title, and the bar walked across every one of its cells.
fn chrome_batches() -> Vec<surface::Writes> {
    fixture_titles();
    let mut ui = surface::Surface::new();
    let mut out = Vec::new();
    let mut writes = surface::Writes::new();
    ui.paint_icons(&mut writes);
    out.push(copy(&writes));
    let frames = [
        view(TITLE_FILLS_BOX, 0, TOTAL, 0, "IDLE"),
        view(TITLE_FILLS_BOX, geometry::RATE_HZ, TOTAL, 1, "PLAYING"),
        view(TITLE_FILLS_BOX, 61 * geometry::RATE_HZ, TOTAL, 9, "PAUSED"),
        view(TITLE_SHORT, 0, TOTAL / 3, 0, "PLAYING"),
    ];
    for v in &frames {
        ui.update(v, &mut writes);
        out.push(copy(&writes));
    }
    for cell in 0..=layout::BAR_CELLS {
        ui.update(
            &view(TITLE_SHORT, 5, TOTAL / 3, cell, "PLAYING"),
            &mut writes,
        );
        out.push(copy(&writes));
    }
    out
}

/// Every write a chrome update makes is taken by the OBJ path: an entry in the chrome's range, or the
/// lower row of a tall object above it. None is left on the foreground map — which is what lets a
/// chrome-only pass take no `commit` — and every entry the run names is inside `OBJ_ENTRY_FIRST..
/// OBJ_ENTRY_LIMIT`, the slots agb's object path does not own.
#[test]
fn every_chrome_write_lands_on_an_obj_entry_and_none_stays_on_the_map() {
    let mut shadow = ObjShadow::new();
    let mut entries = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for (i, batch) in chrome_batches().iter().enumerate() {
        for w in batch.as_slice() {
            match chrome_obj::route(w) {
                Route::Entry { entry, .. } => {
                    assert!(
                        (layout::OBJ_ENTRY_FIRST..layout::OBJ_ENTRY_LIMIT)
                            .contains(&u32::from(entry)),
                        "batch {i}: entry {entry} is outside the chrome's range"
                    );
                    seen.insert(entry);
                }
                Route::Covered => {}
                Route::Bg => panic!(
                    "batch {i}: the write at ({}, {}) was left on the foreground map",
                    w.x, w.y
                ),
            }
        }
        let applied = shadow.apply(batch, |w| {
            panic!("batch {i}: ({}, {}) fell back to the map", w.x, w.y)
        });
        assert_eq!(applied.bg, 0);
        entries += applied.entries;
    }
    assert!(entries > 0, "the run changed no entry");
    // The run draws every item, the clock, the title and the bar: at least that many entries were named.
    assert!(
        seen.len() >= layout::ITEM_SLOTS.len() + layout::ELEMENTS[surface::BAR].w as usize / 8,
        "only {} entries were named",
        seen.len()
    );
}

/// The declared `dy_px` of the OBJ element whose cells or whose moved drawing hold pixel `(px, py)`,
/// if it declares one (ladder step (d)).
fn offset_at(px: u32, py: u32) -> Option<i32> {
    layout::ELEMENTS.iter().find_map(|e| {
        let moved = e.y.checked_add_signed(e.dy_px)?;
        let inside = |top: u32| py >= top && py < top + e.h;
        (e.dy_px != 0
            && e.obj_entry_start != layout::OBJ_ENTRY_NONE
            && px >= e.x
            && px < e.x + e.w
            && (inside(e.y) || inside(moved)))
        .then_some(e.dy_px)
    })
}

/// Whether pixel `(px, py)` is inside an offset element's moved drawing (not merely its cells).
fn offset_drawing_holds(px: u32, py: u32) -> bool {
    layout::ELEMENTS.iter().any(|e| {
        e.dy_px != 0
            && e.obj_entry_start != layout::OBJ_ENTRY_NONE
            && px >= e.x
            && px < e.x + e.w
            && e.y
                .checked_add_signed(e.dy_px)
                .is_some_and(|top| py >= top && py < top + e.h)
    })
}

/// The composite through the OBJ path is the composite through the map, pixel for pixel and cell for
/// cell. This is the claim the preview snapshots rest on: `CHROME-OBJ` changes how the chrome reaches
/// the screen and not what it shows, so the same batches drawn both ways must make one picture.
/// The one declared difference is a `dy_px` (ladder step (d)): an offset element's objects are the
/// map's ink moved by that many pixels, and the cells it moved away from show the backdrop.
#[test]
fn the_obj_composite_is_the_bg_composite_pixel_for_pixel() {
    let mut via_map = preview::Canvas::new();
    let mut via_obj = preview::Canvas::new();
    // The backgrounds alone: what a transparent object pixel shows, and what a pixel an offset
    // element moved away from shows on the OBJ path.
    let mut backdrop = preview::Canvas::new();
    let mut ui = surface::Surface::new();
    let mut writes = surface::Writes::new();
    for canvas in [&mut via_map, &mut via_obj, &mut backdrop] {
        surface::Surface::paint_page(&mut writes);
        canvas.apply_layer(preview::LAYER_SCENE, &writes);
        surface::Surface::paint_blank(&mut writes);
        canvas.apply_layer(preview::LAYER_SCENE, &writes);
        surface::Surface::paint_page(&mut writes);
        canvas.apply_layer(preview::LAYER_CHROME, &writes);
        ui.paint_static(&mut writes);
        canvas.apply_layer(preview::LAYER_CHROME, &writes);
        surface::Surface::paint_page(&mut writes);
        canvas.apply_layer(preview::LAYER_TEXT, &writes);
    }
    for batch in chrome_batches() {
        via_map.apply_layer(preview::LAYER_TEXT, &batch);
        assert_eq!(via_obj.apply_chrome(&batch).bg, 0);
        assert_eq!(
            via_map.ascii(),
            via_obj.ascii(),
            "the character grid differs between the map and the OBJ path"
        );
        for py in 0..layout::SCREEN_ROWS * 8 {
            for px in 0..layout::SCREEN_COLS * 8 {
                let (ov, ob) = via_obj.pixel(px, py);
                let rgb = |(v, b): (u8, u8)| preview::palette_rgb(b, v);
                let Some(dy) = offset_at(px, py) else {
                    // Every pixel no declared offset touches: the map's picture, exactly.
                    let (mv, mb) = via_map.pixel(px, py);
                    assert_eq!(
                        rgb((mv, mb)),
                        rgb((ov, ob)),
                        "pixel ({px}, {py}) differs: map index {mv} bank {mb}, obj index {ov} bank {ob}"
                    );
                    continue;
                };
                // Inside an offset element's cells or its drawing (ladder step (d)): an object's
                // ink is the map's ink `dy_px` away, and anything else is the backdrop — and if the
                // map had ink at that source, the object must have drawn it.
                let source = py.checked_add_signed(-dy);
                if ob & preview::OBJ_PALETTE != 0 {
                    let source = source.expect("an object pixel's source is on screen");
                    assert_eq!(
                        rgb(via_map.pixel(px, source)),
                        rgb((ov, ob)),
                        "pixel ({px}, {py}) is not the map's pixel ({px}, {source}) moved by dy_px {dy}"
                    );
                } else {
                    assert_eq!(
                        rgb(backdrop.pixel(px, py)),
                        rgb((ov, ob)),
                        "pixel ({px}, {py})"
                    );
                    if let Some(source) = source.filter(|_| offset_drawing_holds(px, py)) {
                        assert_eq!(
                            rgb(via_map.pixel(px, source)),
                            rgb(backdrop.pixel(px, source)),
                            "pixel ({px}, {py}): the map has ink at ({px}, {source}) that no object drew"
                        );
                    }
                }
            }
        }
    }
    // And the OBJ side really drew it: the chrome's ink comes from objects, not from the map.
    assert!(via_obj.objects().shown() > 0);
}

/// One 8×16 object per glyph column is sound only because the atlas stores a glyph's two rows as
/// consecutive tiles — what a 1D-mapped tall object reads. Held for every glyph the atlas carries, and
/// the router's half of it: the lower row's write is `Covered`, the top row's is a tall object.
#[test]
fn a_glyph_column_is_one_tall_object_whose_lower_half_is_the_next_tile() {
    for code in 0x20u32..=0x7e {
        let c = char::from_u32(code).unwrap();
        let (Some(top), Some(bottom)) = (glyphs::tile_for(c, 0), glyphs::tile_for(c, 1)) else {
            continue;
        };
        if top == glyphs::BLANK_TILE {
            continue;
        }
        assert_eq!(
            bottom,
            top + 1,
            "{c:?}: the lower row is not the next atlas tile"
        );
    }
    let e = &layout::ELEMENTS[surface::CLOCK];
    let (x, y) = ((e.x / 8) as u8, (e.y / 8) as u8);
    let tile = glyphs::tile_for('1', 0).unwrap();
    let top = surface::Write {
        x,
        y,
        tile,
        bank: chrome::BANK_TEXT,
        source: surface::Source::Glyph,
    };
    let lower = surface::Write {
        y: y + 1,
        tile: tile + 1,
        ..top
    };
    assert_eq!(chrome_obj::route(&lower), Route::Covered);
    let Route::Entry { entry, attrs } = chrome_obj::route(&top) else {
        panic!("the clock's first cell did not route to an entry");
    };
    assert_eq!(Some(entry), surface::obj_entry(surface::CLOCK, 0, 0, 0));
    assert_eq!(
        attrs[0] >> 14,
        0b10,
        "a glyph column is not a tall (8×16) object"
    );
    assert_eq!((attrs[1] >> 14) & 0b11, 0, "a glyph column is not size 0");
    assert_eq!(
        u32::from(attrs[0] & 0xFF),
        e.y,
        "the object's y is not the cell's"
    );
    assert_eq!(
        u32::from(attrs[1] & 0x1FF),
        e.x,
        "the object's x is not the cell's"
    );
    assert_eq!(Some(attrs[2] & 0x3FF), surface::obj_tile_for_glyph(tile));
    assert_eq!(
        (attrs[2] >> 12) as u8,
        surface::obj_palette_bank(),
        "the object does not name the chrome's OBJ bank"
    );
    assert_eq!((attrs[2] >> 10) & 0b11, 0, "the chrome is not priority 0");
    assert_eq!(attrs[3], 0, "a regular object's affine word is not 0");
}

/// The shadow is written sparsely: a batch that re-states what an entry holds changes nothing (so a
/// still frame presents nothing), and a column that loses its glyph **hides** its object rather than
/// drawing a transparent one, which would spend the per-line budget on nothing.
#[test]
fn the_shadow_is_sparse_and_a_blank_column_hides_its_object() {
    let columns = fixture_titles();
    let mut ui = surface::Surface::new();
    let mut shadow = ObjShadow::new();
    let mut writes = surface::Writes::new();
    ui.update(&view(TITLE_FILLS_BOX, 0, TOTAL, 0, "PLAYING"), &mut writes);
    let first = shadow.apply(&writes, |_| {});
    assert!(first.entries > 0);
    assert_eq!(
        shadow.apply(&writes, |_| {}).entries,
        0,
        "re-applying the same batch changed an entry"
    );
    let title = surface::TITLE.expect("the product variant declares a title");
    let last = surface::obj_entry(title, 0, columns - 1, 0).unwrap();
    assert!(
        !chrome_obj::is_hidden(&shadow.entry(last)),
        "the title box's last column draws no glyph"
    );
    ui.update(&view(TITLE_SHORT, 0, TOTAL, 0, "PLAYING"), &mut writes);
    shadow.apply(&writes, |_| {});
    assert!(
        chrome_obj::is_hidden(&shadow.entry(last)),
        "a column a shorter title left blank still shows an object"
    );
    assert_eq!(
        shadow.entry(0),
        chrome_obj::HIDDEN,
        "slot 0 is the ring's, not the shadow's"
    );
    assert_eq!(
        chrome_obj::BYTES,
        layout::OBJ_CHROME_ENTRIES as usize * 8,
        "the shadow is not the derived entry term × 8 B"
    );
}

/// The three OBJ tile blocks the boot upload writes are the plan's, end to end: each starts where the
/// plan put it, is as long as the term it counts, and is a verbatim run of the table it copies.
#[test]
fn the_obj_tile_upload_is_the_plans_three_blocks_verbatim() {
    let blocks = chrome_obj::tile_blocks();
    let expect = [
        (layout::OBJ_GLYPH_BASE, layout::OBJ_GLYPH_TILES),
        (layout::OBJ_ICON_BASE, layout::OBJ_ICON_TILES),
        (layout::OBJ_BAR_BASE, layout::OBJ_BAR_TILES),
    ];
    let mut total = 0;
    for ((base, words), (want_base, want_tiles)) in blocks.iter().zip(expect) {
        assert_eq!(*base, want_base);
        assert_eq!(words.len() as u32, want_tiles * 8);
        total += want_tiles;
    }
    assert_eq!(total, layout::OBJ_CHROME_TILES);
    assert_eq!(
        blocks[2].0 + layout::OBJ_BAR_TILES,
        layout::OBJ_TILES_BUDGET
    );
    // Verbatim: the OBJ copy of the play drawing is the BG tile's bytes.
    let play = surface::obj_tile_for_icon(chrome::ICON_PLAY).unwrap();
    let words = chrome_obj::obj_tile_words(play).unwrap();
    for row in 0..8 {
        let b = &chrome::TILES[chrome::ICON_PLAY as usize][row * 4..row * 4 + 4];
        assert_eq!(words[row], u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    }
}

/// Ladder step (d): a declared `dy_px` moves the bar's **objects** and nothing else. Every bar cell
/// keeps the entry and tile the plan gives its cell, its object is drawn at the cell's own row plus
/// the offset, and the drawing stays inside the title band — the bake's `offset-leaves-band` refusal,
/// checked again on what the router actually emits.
#[test]
fn the_bar_offset_moves_the_object_and_not_the_cell() {
    let e = &layout::ELEMENTS[surface::BAR];
    let band = layout::BANDS
        .iter()
        .find(|b| b.id == e.band)
        .expect("the bar's band is declared");
    let (bx, by) = (e.x / chrome::TILE_PX, e.y / chrome::TILE_PX);
    let mut seen = 0;
    for col in 0..e.w / chrome::TILE_PX {
        let w = surface::Write {
            x: (bx + col) as u8,
            y: by as u8,
            tile: chrome::BAR_FIRST,
            bank: chrome::BANK_CHROME,
            source: surface::Source::Chrome,
        };
        let Route::Entry { entry, attrs } = chrome_obj::route(&w) else {
            panic!("bar column {col} did not route to an entry");
        };
        assert_eq!(Some(entry), surface::obj_entry(surface::BAR, 0, col, 0));
        let y = u32::from(attrs[0] & 0xFF);
        assert_eq!(
            Some(y),
            e.y.checked_add_signed(e.dy_px),
            "bar column {col} is not drawn at its cell row plus dy_px {}",
            e.dy_px
        );
        assert_eq!(u32::from(attrs[1] & 0x1FF), (bx + col) * chrome::TILE_PX);
        assert_eq!(attrs[0] >> 14, 0, "a bar cell is an 8×8 object");
        assert!(
            y >= band.px_y && y + e.h <= band.px_y + band.rows * chrome::TILE_PX,
            "the bar's drawing leaves its band"
        );
        seen += 1;
    }
    assert!(seen > 0);
}
