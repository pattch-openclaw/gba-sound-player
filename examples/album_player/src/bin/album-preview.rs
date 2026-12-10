//! `make album-preview` — the surface as pictures, without a cart.
//!
//! Builds the same boot frame `album_play_main.rs` builds (§5.2's option (c): the chrome/title art,
//! the region, the icons, the start track's title, `0:00` and an empty bar), applies the same map
//! writes the ROM applies, and writes it out as a PNG at 1× and 4× plus the 30×20 character grid
//! beside each. A second frame — paused, a minute in, with the bar a third full — is written too, so
//! the two states that change cells can be compared.
//!
//! **The title, the length and the bar cell come from the album**, not from a string typed here:
//! `assets::ALBUM1` is the same manifest the ROM parses (ALBM1 is the format), `assets::TRACKS` the same pins, and the bar
//! cell is `surface::BarCell::from_samples` on that track's own §6 reciprocal. A preview with a
//! literal length would agree with itself and with nothing else.
//!
//! **It is an instrument, not a witness.** §5.6's legibility rule is judged by a person on a real
//! screen; this exists so that person is not the first to see the layout, and so a mis-addressed row
//! is a host run rather than a flashing session. What it *does* share with the ROM is the code that
//! decides the cells (`surface`), the tiles both tilesets upload (`chrome`, `glyphs`) and the
//! palette table — so a picture that is wrong here is wrong on hardware for the same reason.
//!
//! Host-only: `src/bin/` is not built for the GBA target (`make album-rom` names `--bin album-play`),
//! and this file would not link there — it wants `std::fs`.

use album_player::{assets, chrome, geometry, meta::Album, preview, surface};

/// The gate's start track (the ROM's `START_TRACK`); the product starts from track 0 in 2b.
const START_TRACK: usize = 1;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "album-preview".to_string());

    // The focus indicator is an OBJ from UI-4 (ALBUM-UI.md §4.2 option C): this host
    // composite draws BG cells only, so it has no picture of the ring. `View.focus` is `None`
    // on purpose — UI-4's witness is `scripts/sprite_audit.py`'s unpacking report and the
    // ROM, not this instrument (§10 C19). Before UI-4 this instrument carried a
    // `ALBUM_PREVIEW_FOCUS=<id>` argument that drew the caret tile; there is no caret tile
    // any more, so the argument is gone with it.
    let focus = None;

    let album = match Album::parse(assets::ALBUM1) {
        Ok(album) => album,
        Err(refusal) => {
            eprintln!("album-preview: the manifest was refused: {refusal}");
            std::process::exit(1);
        }
    };
    let track = album.track(START_TRACK as u32);
    let title = album.track_title(START_TRACK as u32);
    let total_samples = assets::TRACKS[START_TRACK].n_samples;

    let mut ui = surface::Surface::new();
    let mut canvas = preview::Canvas::new();
    let mut writes = surface::Writes::new();

    // The three layers, bottom to top: scene, chrome/title art, foreground (glyphs, icons, bar).
    // Bottom-to-top is agb's *priority* order (P2, P1, P0); the BG numbers the same three carry are
    // BG1, BG0, BG2, because agb assigns the hardware BG index by `show` order — see
    // `preview::LAYER_SCENE`, which spells out why the two namings are not the same list.
    //
    // Since `CHROME-OBJ` the chrome's hot set (item drawings, clock, state word, title, bar) is OBJ:
    // `Canvas::apply_chrome` routes each chrome batch through `chrome_obj::route` into the same range
    // shadow the ROM's vblank handler presents, and the composite draws those objects above the three
    // backgrounds. The foreground layer keeps its page fill and nothing else on the product variant.
    // The picture is meant **not** to move: the same cells, the same geometry, the same tiles and
    // palette, reaching the screen by a different path — so a snapshot that changed here would be the
    // OBJ path drawing something the BG path did not.
    //
    // The page fill is transparent and is what stops any visible cell depending on agb's reserved
    // blank tile; the preview draws it and then falls through it, which is what the hardware does.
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
    ui.paint_icons(&mut writes);
    let mut fallback = canvas.apply_chrome(&writes).bg;

    let boot = surface::View {
        title,
        elapsed_samples: 0,
        total_samples,
        bar_cell: surface::BarCell::new(0),
        // The boot composite is the unplayed frame: a press would start audio, so the icon is the triangle.
        shows_play: false,
        state_word: "PLAYING",
        // Always `None`: the indicator is an OBJ and this composite draws BG cells only
        // (UI-4, §10 C19).
        focus,
    };
    ui.update(&boot, &mut writes);
    fallback += canvas.apply_chrome(&writes).bg;
    write(&canvas, &format!("{out}-1x.png"));
    for row in canvas.ascii() {
        println!("{row}");
    }

    let elapsed = 61 * geometry::RATE_HZ;
    let later = surface::View {
        title,
        elapsed_samples: elapsed,
        total_samples,
        bar_cell: surface::BarCell::from_samples(elapsed, track.recip),
        shows_play: true,
        state_word: "PAUSED",
        focus,
    };
    ui.update(&later, &mut writes);
    fallback += canvas.apply_chrome(&writes).bg;
    write(&canvas, &format!("{out}-4x.png"));

    println!();
    println!(
        "wrote {out}-1x.png (1x, 240x160), {out}-4x.png (4x, 960x640) and a .txt grid beside each"
    );
    println!("focus: none — the ring is on agb's object path, which this composite does not model");
    println!(
        "obj: chrome {} entries shown of {} (range {}..{}), {} write(s) left on the foreground map",
        canvas.objects().shown(),
        album_player::chrome_obj::ENTRIES,
        album_player::layout::OBJ_ENTRY_FIRST,
        album_player::layout::OBJ_ENTRY_LIMIT,
        fallback
    );
    println!(
        "album: {} tracks, track {START_TRACK} \"{title}\" {total_samples} samples; palette: bank 0/1 = {} ({} roles from {}), tiles = atlas 188 + chrome {}",
        album.n_tracks(),
        album_player::layout::CHROME_PALETTE_ROLES.join("/"),
        album_player::layout::CHROME_PALETTE_ROLES.len(),
        album_player::layout::CHROME_PALETTE_SOURCE,
        chrome::TILE_COUNT
    );
}

fn write(canvas: &preview::Canvas, path: &str) {
    let scale = if path.contains("-4x") { 4 } else { 1 };
    match canvas.save(path, scale) {
        Ok(()) => {}
        Err(error) => {
            eprintln!("{path}: {error}");
            std::process::exit(1);
        }
    }
}
