//! Real music industry exports & imports via `studio-io`:
//! 1. Standard MIDI File (`.mid`) lossless export & import (`encode_midi` / `decode_midi`)
//! 2. Pure-integer 16-bit PCM WAV export (`encode_wav_mono_i16`)
//! 3. Printable A4 Sheet Music PDF 1.4 (`PdfDoc` / `PdfPage::a4()`)
//! 4. `.score.json` project serialization & parsing

use alloc::{format, string::String, vec::Vec};
use studio_io::{
    decode_midi, encode_midi, encode_wav_mono_i16, MidiNote, PdfColor, PdfDoc, PdfFont, PdfPage,
};

use crate::model::{
    NoteDuration, ScoreDoc, StepEvent, BEATS_PER_BAR, MAX_BPM, MIN_BPM, NUM_BARS, NUM_STEPS,
};
use crate::synth::{render_score_pcm, SAMPLE_RATE};
use crate::theory::{
    chord_guitar_voicing_low_to_high, diatonic_pos_and_accidental, fold_to_staff_range,
    format_voicing_tab, key_name, key_sig_accidentals, midi_note_name, scale_notes_string,
    ChordQuality, ChordSpec, ScaleKind, FLAT_SIG_POS, SHARP_SIG_POS,
};

pub const MIDI_PPQ: u16 = 480;

/// Export the 4-bar score (Channel 0 melody + Channel 1 bar chords) as Standard MIDI (SMF).
pub fn export_midi_bytes(doc: &ScoreDoc) -> Vec<u8> {
    let mut notes: Vec<MidiNote> = Vec::with_capacity(NUM_STEPS + NUM_BARS * 4);
    let q = MIDI_PPQ as u32;

    // Channel 0: Melody steps
    for (i, ev) in doc.steps.iter().enumerate() {
        if let Some(pitch) = ev.pitch {
            notes.push(MidiNote {
                tick: (i as u32) * q,
                duration: ev.duration.ticks(MIDI_PPQ),
                channel: 0,
                pitch,
                velocity: 104,
            });
        }
    }

    // Channel 1: Bar harmony chords (root-position octave-3 voicing for lossless round-trip)
    let bar_ticks = (BEATS_PER_BAR as u32) * q;
    for b in 0..NUM_BARS {
        for pitch in doc.chords[b].midi_voicing_bass() {
            notes.push(MidiNote {
                tick: (b as u32) * bar_ticks,
                duration: bar_ticks,
                channel: 1,
                pitch,
                velocity: 68,
            });
        }
    }

    encode_midi(doc.bpm, MIDI_PPQ, &notes)
}

/// Import a Standard MIDI File (`.mid`) into `doc`, restoring BPM, melody steps (pitch + duration),
/// and harmony chords losslessly.
pub fn import_midi_bytes(bytes: &[u8], doc: &mut ScoreDoc) -> Result<usize, String> {
    let (bpm, ppq, notes) =
        decode_midi(bytes).ok_or_else(|| String::from("Invalid or unsupported MIDI file"))?;
    let q = (ppq as u32).max(48);
    let mut new_steps = [StepEvent::rest(); NUM_STEPS];
    let mut bar_chords_notes: [Vec<u8>; NUM_BARS] =
        [Vec::new(), Vec::new(), Vec::new(), Vec::new()];

    let mut ch0_count = 0usize;
    let mut has_ch0 = false;
    for n in &notes {
        if n.channel == 0 {
            has_ch0 = true;
            break;
        }
    }

    for n in &notes {
        if n.channel == 1 && has_ch0 {
            let bar = ((n.tick + q) / (q * BEATS_PER_BAR as u32)) as usize;
            if bar < NUM_BARS {
                bar_chords_notes[bar].push(n.pitch);
            }
        } else if n.channel == 0 || !has_ch0 {
            let step = ((n.tick + q / 2) / q) as usize;
            if step < NUM_STEPS {
                let dur = NoteDuration::from_ticks(n.duration, ppq);
                new_steps[step] = StepEvent::note(fold_to_staff_range(n.pitch), dur);
                ch0_count += 1;
            }
        }
    }

    doc.bpm = bpm.clamp(MIN_BPM, MAX_BPM);
    doc.steps = new_steps;
    for b in 0..NUM_BARS {
        if let Some(ch) = ChordSpec::from_midi_notes(&bar_chords_notes[b]) {
            doc.chords[b] = ch;
        }
    }
    Ok(ch0_count)
}

/// Export pure-integer electric-piano rendered 16-bit mono WAV (`22,050 Hz`).
pub fn export_wav_bytes(doc: &ScoreDoc) -> Vec<u8> {
    let pcm = render_score_pcm(doc);
    encode_wav_mono_i16(&pcm, SAMPLE_RATE)
}

fn midi_to_abc_note(midi: u8, flats: bool) -> String {
    const SHARP_ABC: [&str; 12] = [
        "C", "^C", "D", "^D", "E", "F", "^F", "G", "^G", "A", "^A", "B",
    ];
    const FLAT_ABC: [&str; 12] = [
        "C", "_D", "D", "_E", "E", "F", "_G", "G", "_A", "A", "_B", "B",
    ];
    let pc = (midi % 12) as usize;
    let base = if flats { FLAT_ABC[pc] } else { SHARP_ABC[pc] };
    let oct = (midi as i32 / 12) - 1;
    let mut out = String::new();
    if oct <= 4 {
        out.push_str(base);
        for _ in oct..4 {
            out.push(',');
        }
    } else {
        for ch in base.chars() {
            out.push(ch.to_ascii_lowercase());
        }
        for _ in 5..oct {
            out.push('\'');
        }
    }
    out
}

/// Export the 4-bar score in standard ASCII ABC notation (`X:1`, `T:`, `M:4/4`, `L:1/4`, `Q:`, `K:`).
pub fn export_abc_text(doc: &ScoreDoc) -> String {
    let flats = doc.flats();
    let mode_suffix = match doc.scale {
        ScaleKind::Major | ScaleKind::Pentatonic => "",
        ScaleKind::NaturalMinor | ScaleKind::Blues => "m",
        ScaleKind::Dorian => "dor",
    };
    let mut out = format!(
        "X:1\nT:{}\nM:4/4\nL:1/4\nQ:1/4={}\nK:{}{}\n",
        doc.title,
        doc.bpm,
        key_name(doc.key_pc),
        mode_suffix
    );
    for bar in 0..NUM_BARS {
        if bar > 0 {
            out.push_str(" | ");
        }
        let ch = doc.chords[bar].symbol(flats);
        out.push_str(&format!("\"{}\" ", ch));
        for beat in 0..BEATS_PER_BAR {
            if beat > 0 {
                out.push(' ');
            }
            let ev = doc.steps[bar * BEATS_PER_BAR + beat];
            match ev.pitch {
                Some(p) => {
                    out.push_str(&midi_to_abc_note(p, flats));
                    match ev.duration {
                        NoteDuration::Half => out.push('2'),
                        NoteDuration::Quarter => {}
                        NoteDuration::Eighth => out.push_str("/2"),
                    }
                }
                None => out.push('z'),
            }
        }
    }
    out.push_str(" |]\n");
    out
}

/// Export a crisp, printable **A4 Sheet Music PDF 1.4** (`595 x 842 pt`) featuring:
/// - Title, Key/Scale/Tempo header
/// - Engraved 5-line Treble Staff systems (Bars 1-2 & Bars 3-4) with Treble Clef curve,
///   Key Signature, 4/4 Time Signature, Barlines, Chord Symbols, Ledger Lines, Stems, Flags & Rests
/// - 4 Guitar Chord Voicing Diagrams & Scale Theory Reference card
pub fn export_pdf_bytes(doc: &ScoreDoc) -> Vec<u8> {
    let mut pdf = PdfDoc::new(&doc.title);
    pdf.author = String::from("ScoreStudio · FreeModOS");
    let mut page = PdfPage::a4(); // 595 x 842 pt

    let ink = PdfColor::rgb(20, 26, 38);
    let muted = PdfColor::rgb(90, 102, 122);
    let accent = PdfColor::rgb(37, 99, 235);
    let gold = PdfColor::rgb(180, 118, 16);
    let staff_gray = PdfColor::rgb(48, 56, 70);
    let paper_tint = PdfColor::rgb(248, 246, 240);
    let rule_col = PdfColor::rgb(214, 218, 226);

    // Subtle ivory header band
    page.fill_rect(36, 32, 523, 66, paper_tint);
    page.stroke_rect(36, 32, 523, 66, rule_col, 8);
    page.draw_text(52, 60, 20, PdfFont::HelveticaBold, ink, &doc.title);
    let subtitle = format!(
        "Key: {} {}   |   Time: 4/4   |   Tempo: {} BPM   |   Chords: {}",
        key_name(doc.key_pc),
        doc.scale.name(),
        doc.bpm,
        doc.chords_summary()
    );
    page.draw_text(52, 82, 10, PdfFont::Helvetica, muted, &subtitle);
    page.draw_text(448, 56, 9, PdfFont::HelveticaOblique, accent, "ScoreStudio A4 Engraving");

    // Draw two engraved 2-bar treble staff systems (System 1: Bars 1-2, System 2: Bars 3-4)
    let system_ys = [180i32, 360i32]; // top line F5 y_top in pt
    let flats = doc.flats();
    let sig_acc = key_sig_accidentals(doc.key_pc, doc.scale);

    for (sys_idx, &top_line_y) in system_ys.iter().enumerate() {
        let left_x = 46i32;
        let right_x = 549i32;
        let line_sp = 10i32; // 10 pt between staff lines -> 5 pt per diatonic half-step
        let bot_line_y = top_line_y + line_sp * 4; // E4

        // System label
        let bar_start = sys_idx * 2;
        page.draw_text(
            left_x,
            top_line_y - 36,
            9,
            PdfFont::HelveticaOblique,
            muted,
            &format!("Bars {} - {}", bar_start + 1, bar_start + 2),
        );

        // 5 Staff Lines (F5, D5, B4, G4, E4)
        for li in 0..5 {
            let y = top_line_y + li * line_sp;
            page.draw_line(left_x, y, right_x, y, staff_gray, 8);
        }

        // Left vertical brace barline
        page.draw_line(left_x, top_line_y, left_x, bot_line_y, ink, 14);

        // Stylized Treble Clef (G-clef) Bezier & spiral
        let cx = left_x + 18;
        page.draw_line(cx, top_line_y - 12, cx, bot_line_y + 12, ink, 14);
        page.draw_bezier(
            cx,
            top_line_y - 12,
            cx + 12,
            top_line_y - 4,
            cx - 10,
            top_line_y + 18,
            cx + 6,
            bot_line_y - 10,
            ink,
            14,
        );
        page.draw_bezier(
            cx + 6,
            bot_line_y - 10,
            cx + 12,
            bot_line_y + 2,
            cx - 12,
            bot_line_y + 4,
            cx - 4,
            bot_line_y - 12,
            ink,
            13,
        );

        // Key signature accidentals
        let mut sig_x = left_x + 36;
        if sig_acc > 0 {
            for &pos in SHARP_SIG_POS.iter().take(sig_acc as usize) {
                let y = bot_line_y - (pos - 2) * (line_sp / 2) + 4;
                page.draw_text(sig_x, y, 10, PdfFont::HelveticaBold, ink, "#");
                sig_x += 7;
            }
        } else if sig_acc < 0 {
            for &pos in FLAT_SIG_POS.iter().take((-sig_acc) as usize) {
                let y = bot_line_y - (pos - 2) * (line_sp / 2) + 4;
                page.draw_text(sig_x, y, 10, PdfFont::HelveticaBold, ink, "b");
                sig_x += 7;
            }
        }

        // Time signature 4/4 on System 1
        let notes_start_x = if sys_idx == 0 {
            let tx = sig_x + 4;
            page.draw_text(tx, top_line_y + 17, 14, PdfFont::HelveticaBold, ink, "4");
            page.draw_text(tx, top_line_y + 37, 14, PdfFont::HelveticaBold, ink, "4");
            tx + 24
        } else {
            sig_x + 12
        };

        let usable_w = right_x - notes_start_x - 8;
        let bar_w = usable_w / 2;
        let step_w = bar_w / 4;

        // Middle barline & end barline (double barline on System 2)
        let mid_x = notes_start_x + bar_w;
        page.draw_line(mid_x, top_line_y, mid_x, bot_line_y, ink, 10);
        if sys_idx == 1 {
            page.draw_line(right_x - 5, top_line_y, right_x - 5, bot_line_y, ink, 10);
            page.draw_line(right_x, top_line_y, right_x, bot_line_y, ink, 24);
        } else {
            page.draw_line(right_x, top_line_y, right_x, bot_line_y, ink, 10);
        }

        // Draw 2 bars × 4 beats
        for local_bar in 0..2 {
            let bar_idx = bar_start + local_bar;
            let bx = notes_start_x + (local_bar as i32) * bar_w;
            let chord_sym = doc.chords[bar_idx].symbol(flats);
            page.draw_text(bx + 8, top_line_y - 16, 13, PdfFont::HelveticaBold, accent, &chord_sym);

            for beat in 0..4 {
                let step_idx = bar_idx * 4 + beat;
                let nx = bx + (beat as i32) * step_w + step_w / 2;
                let ev = doc.steps[step_idx];
                match ev.pitch {
                    Some(midi) => {
                        let (pos, acc) = diatonic_pos_and_accidental(midi, flats);
                        // E4 = pos 2 -> bot_line_y; each diatonic step = -5 pt
                        let ny = bot_line_y - (pos - 2) * (line_sp / 2);

                        // Ledger lines (C4 = pos 0; A5 = pos 12; C6 = pos 14)
                        if pos <= 0 {
                            let ly = bot_line_y + line_sp;
                            page.draw_line(nx - 9, ly, nx + 9, ly, staff_gray, 8);
                        }
                        if pos >= 12 {
                            let ly = top_line_y - line_sp;
                            page.draw_line(nx - 9, ly, nx + 9, ly, staff_gray, 8);
                        }
                        if pos >= 14 {
                            let ly = top_line_y - line_sp * 2;
                            page.draw_line(nx - 9, ly, nx + 9, ly, staff_gray, 8);
                        }

                        // Accidental glyph if sharp/flat
                        if acc != 0 {
                            let g = if acc > 0 { "#" } else { "b" };
                            page.draw_text(nx - 14, ny + 4, 10, PdfFont::HelveticaBold, ink, g);
                        }

                        // Notehead: hollow for Half, filled for Quarter/Eighth
                        if ev.duration == NoteDuration::Half {
                            page.fill_rect(nx - 5, ny - 3, 10, 7, PdfColor::rgb(255, 255, 255));
                            page.stroke_rect(nx - 5, ny - 3, 10, 7, ink, 14);
                        } else {
                            page.fill_rect(nx - 5, ny - 3, 10, 7, ink);
                        }

                        // Stem (UP on right if pos < 6 [B4], DOWN on left if pos >= 6)
                        if pos < 6 {
                            let sx = nx + 5;
                            let sy_top = ny - 28;
                            page.draw_line(sx, ny, sx, sy_top, ink, 10);
                            if ev.duration == NoteDuration::Eighth {
                                page.draw_bezier(
                                    sx,
                                    sy_top,
                                    sx + 10,
                                    sy_top + 6,
                                    sx + 8,
                                    sy_top + 14,
                                    sx + 2,
                                    sy_top + 18,
                                    ink,
                                    12,
                                );
                            }
                        } else {
                            let sx = nx - 5;
                            let sy_bot = ny + 28;
                            page.draw_line(sx, ny, sx, sy_bot, ink, 10);
                            if ev.duration == NoteDuration::Eighth {
                                page.draw_bezier(
                                    sx,
                                    sy_bot,
                                    sx + 10,
                                    sy_bot - 6,
                                    sx + 8,
                                    sy_bot - 14,
                                    sx + 2,
                                    sy_bot - 18,
                                    ink,
                                    12,
                                );
                            }
                        }

                        // Small note pitch caption under staff
                        let lbl = midi_note_name(midi, flats);
                        page.draw_text(nx - 7, bot_line_y + 34, 8, PdfFont::Courier, muted, &lbl);
                    }
                    None => {
                        // Crisp Quarter Rest zig-zag marker
                        let ry = top_line_y + 12;
                        page.draw_line(nx - 2, ry, nx + 3, ry + 6, ink, 12);
                        page.draw_line(nx + 3, ry + 6, nx - 3, ry + 13, ink, 12);
                        page.draw_line(nx - 3, ry + 13, nx + 2, ry + 20, ink, 12);
                        page.draw_text(nx - 7, bot_line_y + 34, 8, PdfFont::Courier, muted, "rest");
                    }
                }
            }
        }
    }

    // Bottom Section: Guitar Chord Diagrams (4 boxes) + Scale Theory Reference
    let box_y = 515i32;
    page.draw_text(
        46,
        box_y - 14,
        12,
        PdfFont::HelveticaBold,
        ink,
        "Guitar Chord Voicings & Scale Theory",
    );
    page.draw_line(46, box_y - 6, 549, box_y - 6, rule_col, 8);

    for b in 0..NUM_BARS {
        let bx = 46 + (b as i32) * 128;
        let chord = doc.chords[b];
        let voicing = chord_guitar_voicing_low_to_high(chord);
        let sym = chord.symbol(flats);
        let tab = format_voicing_tab(voicing);

        page.fill_rect(bx, box_y + 6, 118, 128, paper_tint);
        page.stroke_rect(bx, box_y + 6, 118, 128, rule_col, 8);
        page.draw_text(bx + 10, box_y + 24, 12, PdfFont::HelveticaBold, accent, &format!("Bar {}: {}", b + 1, sym));
        page.draw_text(bx + 10, box_y + 38, 8, PdfFont::Courier, muted, &tab);

        // Mini 6-string x 4-fret chord box
        let gx = bx + 20;
        let gy = box_y + 54;
        let gw = 75; // 5 intervals of 15 pt
        let gh = 56; // 4 frets of 14 pt
        // Determine base fret offset if barre > 4
        let max_f = voicing.iter().flatten().copied().max().unwrap_or(0);
        let base_fret = if max_f > 4 {
            voicing.iter().flatten().copied().filter(|&f| f > 0).min().unwrap_or(1)
        } else {
            1
        };
        if base_fret == 1 {
            page.draw_line(gx, gy, gx + gw, gy, ink, 22); // nut
        } else {
            page.draw_line(gx, gy, gx + gw, gy, staff_gray, 8);
            page.draw_text(gx - 15, gy + 12, 8, PdfFont::HelveticaBold, gold, &format!("{base_fret}f"));
        }
        for f in 1..=4 {
            let fy = gy + f * 14;
            page.draw_line(gx, fy, gx + gw, fy, staff_gray, 7);
        }
        for s in 0..6 {
            let sx = gx + s * 15;
            page.draw_line(sx, gy, sx, gy + gh, staff_gray, 7);
            match voicing[s as usize] {
                None => page.draw_text(sx - 3, gy - 4, 8, PdfFont::HelveticaBold, muted, "x"),
                Some(0) => page.draw_text(sx - 3, gy - 4, 8, PdfFont::HelveticaBold, accent, "o"),
                Some(fr) => {
                    let rel = (fr as i32 - base_fret as i32 + 1).clamp(1, 4);
                    let dy = gy + (rel - 1) * 14 + 7;
                    page.fill_rect(sx - 3, dy - 3, 7, 7, gold);
                }
            }
        }
        page.draw_text(bx + 10, box_y + 125, 8, PdfFont::Helvetica, muted, &chord.tones_string(flats));
    }

    // Scale summary footer card
    let foot_y = 674i32;
    page.fill_rect(46, foot_y, 503, 56, paper_tint);
    page.stroke_rect(46, foot_y, 503, 56, rule_col, 8);
    page.draw_text(
        58,
        foot_y + 22,
        11,
        PdfFont::HelveticaBold,
        ink,
        &format!(
            "Active Scale: {} {} ({})",
            key_name(doc.key_pc),
            doc.scale.name(),
            doc.scale.formula()
        ),
    );
    page.draw_text(
        58,
        foot_y + 42,
        10,
        PdfFont::Courier,
        accent,
        &format!("Scale Notes: {}", scale_notes_string(doc.key_pc, doc.scale)),
    );

    page.draw_text(
        46,
        808,
        8,
        PdfFont::Helvetica,
        muted,
        "Generated by ScoreStudio (MIT) — Native FreeModOS Pure-Integer Music Notation & Theory Studio",
    );

    pdf.add_page(page);
    pdf.finish()
}

// ---- `.score.json` Serialization & Zero-Panic Pure-Integer Parser ----

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn serialize_score_json(doc: &ScoreDoc) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str("{\n");
    out.push_str("  \"format\": \"scorestudio-v1\",\n");
    out.push_str(&format!("  \"title\": \"{}\",\n", escape_json(&doc.title)));
    out.push_str(&format!("  \"key_pc\": {},\n", doc.key_pc % 12));
    out.push_str(&format!("  \"scale\": \"{}\",\n", doc.scale.json_id()));
    out.push_str(&format!("  \"bpm\": {},\n", doc.bpm));
    out.push_str("  \"chords\": [");
    for (i, ch) in doc.chords.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!(
            "{{\"root\":{},\"quality\":\"{}\"}}",
            ch.root_pc % 12,
            ch.quality.json_id()
        ));
    }
    out.push_str("],\n");
    out.push_str("  \"steps\": [\n");
    for (i, ev) in doc.steps.iter().enumerate() {
        let pitch_str = match ev.pitch {
            Some(p) => format!("{p}"),
            None => String::from("null"),
        };
        let comma = if i + 1 < NUM_STEPS { "," } else { "" };
        out.push_str(&format!(
            "    {{\"pitch\":{},\"dur\":\"{}\"}}{}\n",
            pitch_str,
            ev.duration.json_id(),
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

fn find_json_str<'a>(src: &'a str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = src.find(&needle)?;
    let rest = &src[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn find_json_u32(src: &str, key: &str) -> Option<u32> {
    let needle = format!("\"{key}\"");
    let idx = src.find(&needle)?;
    let rest = &src[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if after.starts_with("null") {
        return None;
    }
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

fn extract_bracket_array<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let idx = src.find(&needle)?;
    let rest = &src[idx + needle.len()..];
    let open = rest.find('[')?;
    let body = &rest[open + 1..];
    let mut depth = 1i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in body.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&body[..i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_objects(arr: &str) -> Vec<&str> {
    let mut objs = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in arr.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start.take() {
                        objs.push(&arr[s..=i]);
                    }
                }
            }
            _ => {}
        }
    }
    objs
}

pub fn parse_score_json(json: &str) -> Result<ScoreDoc, String> {
    if !json.contains("\"steps\"") {
        return Err(String::from("Missing 'steps' field in .score.json"));
    }
    let mut doc = ScoreDoc::new();
    if let Some(t) = find_json_str(json, "title") {
        if !t.trim().is_empty() {
            doc.title = t;
        }
    }
    if let Some(k) = find_json_u32(json, "key_pc") {
        doc.key_pc = (k % 12) as u8;
    }
    if let Some(sc) = find_json_str(json, "scale") {
        doc.scale = ScaleKind::from_json_id(&sc);
    }
    if let Some(b) = find_json_u32(json, "bpm") {
        doc.bpm = (b as u16).clamp(MIN_BPM, MAX_BPM);
    }
    if let Some(arr) = extract_bracket_array(json, "chords") {
        for (i, obj) in split_objects(arr).into_iter().take(NUM_BARS).enumerate() {
            let root = find_json_u32(obj, "root").unwrap_or(0) as u8;
            let qual = find_json_str(obj, "quality")
                .map(|q| ChordQuality::from_json_id(&q))
                .unwrap_or(ChordQuality::Major);
            doc.chords[i] = ChordSpec::new(root, qual);
        }
    }
    if let Some(arr) = extract_bracket_array(json, "steps") {
        let mut steps = [StepEvent::rest(); NUM_STEPS];
        for (i, obj) in split_objects(arr).into_iter().take(NUM_STEPS).enumerate() {
            let dur = find_json_str(obj, "dur")
                .map(|d| NoteDuration::from_json_id(&d))
                .unwrap_or(NoteDuration::Quarter);
            let pitch = find_json_u32(obj, "pitch").map(|p| fold_to_staff_range(p as u8));
            steps[i] = StepEvent { pitch, duration: dur };
        }
        doc.steps = steps;
    }
    Ok(doc)
}
