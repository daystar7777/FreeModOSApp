//! Built-in starter books shipped with BookRead so first launch is rich,
//! engaging, and immediately demonstrates chapters, typography, quotes, and themes.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::epub::{Block, BlockKind, Book, BookFormat, Chapter};

pub fn starter_books() -> Vec<Book> {
    vec![
        systems_craft_book(),
        meditations_book(),
        typography_guide_book(),
        orbit_fable_book(),
    ]
}

fn b(kind: BlockKind, text: &str) -> Block {
    Block::new(kind, text)
}

fn systems_craft_book() -> Book {
    Book {
        id: String::from("builtin:systems-craft"),
        title: String::from("The Art of Systems Craft"),
        author: String::from("Eleanor Vance"),
        format: BookFormat::BuiltIn,
        source_path: None,
        accent_rgb: (180, 83, 9),
        chapters: vec![
            Chapter {
                title: String::from("Why Small Tools Endure"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "Perfection is achieved not when there is nothing more to add, but when there is nothing left to take away.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Every decade brings a wave of software that promises to unify every workflow inside a single towering monument. Yet when we look at the tools engineers still trust twenty years later, we rarely find monuments. We find small, focused instruments: an editor that opens in a blink, a reader that remembers your page without asking for an account, a utility whose entire state fits in a plain text file.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Small tools respect a quiet contract with their reader. They start instantly, render cleanly, keep their promises offline, and refuse to turn a moment of quiet study into a parade of notifications. When an application owns only one craft, every pixel of its window can serve that craft directly.",
                    ),
                    b(BlockKind::Heading2, "Three Hallmarks of Quiet Software"),
                    b(
                        BlockKind::Bullet,
                        "Predictable latency: every click, page turn, and keystroke completes within a single frame.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Legible state: bookmarks and reading positions live in human-readable files under your home directory.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Honest surfaces: calm margins, legible contrast, and clear visual hierarchy without clutter.",
                    ),
                    b(BlockKind::Rule, ""),
                    b(
                        BlockKind::Paragraph,
                        "Notice how reading changes when a page stops competing for your attention. The eye settles into a steady cadence from left margin to right, paragraphs become rooms you can inhabit, and the computer briefly disappears behind the words.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Memory, Safety, and Stillness"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "A dependable program treats failure as a normal weather condition rather than an exotic catastrophe. Files may be truncated, directories may not yet exist, and an archive opened from a removable drive may carry unexpected bytes.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "When parsing binary formats such as EPUB containers or compressed streams, explicit bounds checks and bounded allocations turn fragile assumptions into calm invariants. Nothing ever needs to panic simply because an input byte disagreed with our expectations.",
                    ),
                    b(BlockKind::Heading3, "The Principle of Bounded Work"),
                    b(
                        BlockKind::Code,
                        "fn read_bounded(len: usize, limit: usize) -> Result<usize, Error> {\n    if len > limit { return Err(Error::TooLarge); }\n    Ok(len)\n}",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Calm software does less hidden work. Instead of re-wrapping an entire volume on every pointer motion, it caches the measured lines of the current chapter and invalidates that cache only when the typography or column measure genuinely changes.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Typography on Pixel Grids"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "Good typography is invisible until it is absent; great typography makes long passages feel effortless.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "On a crisp desktop display, legibility depends less on ornate ornament than on four quiet numbers: font size, line height, column measure, and foreground-to-background contrast. Too wide a line forces the eye to lose its place on the return sweep; too tight a line height fuses adjacent sentences into a wall of grey.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Try switching between Dark, Sepia, and Light themes in the toolbar above. Dark reduces glare in dim rooms, Sepia softens contrast into warm paper tones for extended sessions, and Light matches bright daytime workspaces.",
                    ),
                    b(BlockKind::Heading2, "Rhythm and Breathing Room"),
                    b(
                        BlockKind::Paragraph,
                        "Generous margins are not wasted pixels. They frame the text block the way a mat frames a photograph, isolating the active line from window chrome and letting the reader rest between paragraphs.",
                    ),
                ],
            },
            Chapter {
                title: String::from("The Geometry of Interfaces"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Desktop applications thrive when spatial memory stays stable. Chapters belong on the left, the reading sheet anchors the center, and navigation cues remain anchored where your hand expects them.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Keyboard and pointer should agree: every toolbar button has a single-key equivalent.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Focus mode matters: collapsing the sidebar widens the canvas while preserving an ideal reading column.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Progress should inform without nagging: a quiet hairline bar along the status strip tells you how far you have travelled.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Offline First, Always Ready"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Books predate networks by millennia, and a reader should never require an internet socket just to turn a page. Your library belongs on local storage, immediately reachable on an airplane, in a lab, or inside an isolated workstation.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Place any .epub, .md, or .txt file in /home or /home/Documents, open the Library tab, and BookRead discovers it immediately without indexing daemons or cloud sync prompts.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Notes on Long-Lived Software"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "Write code for the reader who will open the file five winters from now, wondering why a line exists.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Longevity in software is mostly restraint. Keep modules small, keep pure logic separate from platform rendering so unit tests can verify every parser and edge case in milliseconds, and leave behind clear trails of intent.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Thank you for reading this starter volume. Press N or click Library above to explore the other books in your shelf, or press B to leave a bookmark on any passage worth keeping.",
                    ),
                ],
            },
        ],
    }
}

fn meditations_book() -> Book {
    Book {
        id: String::from("builtin:meditations"),
        title: String::from("Meditations (Selections)"),
        author: String::from("Marcus Aurelius"),
        format: BookFormat::BuiltIn,
        source_path: None,
        accent_rgb: (67, 56, 202),
        chapters: vec![
            Chapter {
                title: String::from("Book I: Debts and Lessons"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "From my grandfather Verus I learned good morals and the government of my temper. From the reputation and remembrance of my father, modesty and a manly character.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "From my mother, piety and beneficence, and abstinence not only from evil deeds, but even from evil thoughts; and further, simplicity in my way of living, far removed from the habits of the rich.",
                    ),
                    b(
                        BlockKind::Quote,
                        "From Rusticus I received the impression that my character required improvement and discipline; and from him I learned not to be led astray to sophistic emulation, nor to writing on speculative matters.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "From Apollonius I learned freedom of will and undeviating steadiness of purpose; and to look to nothing else, not even for a moment, except to reason; and to be always the same, in sharp pains, on the occasion of the loss of a child, and in long illness.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Book II: At Dawn"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Begin the morning by saying to thyself: I shall meet with the busybody, the ungrateful, arrogant, deceitful, envious, unsocial. All these things happen to them by reason of their ignorance of what is good and evil.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Perform every act of thy life as though it were the very last, laying aside all carelessness and passionate aversion from the commands of reason, and all hypocrisy, and self-love, and discontent with the portion which has been given to thee.",
                    ),
                    b(
                        BlockKind::Quote,
                        "Remember how long thou hast been putting off these things, and how often thou hast received an opportunity from the gods, and yet dost not use it.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Book III: The Inner Citadel"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Waste not the remainder of thy life in thoughts about others, when thou dost not refer thy thoughts to some object of common utility. For thou losest the opportunity of doing something else when thou hast such thoughts.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Look within. Within is the fountain of good, and it will ever bubble up, if thou wilt ever dig.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Never value anything as profitable to thyself which shall compel thee to break thy promise, to lose thy self-respect, to hate any man, to suspect, to curse, to act the hypocrite, or to desire anything which needs walls and curtains.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Book IV: The River of Time"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "Time is a sort of river of passing events, and strong is its current; no sooner is a thing brought to sight than it is swept by and another takes its place.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Men seek retreats for themselves, houses in the country, sea-shores, and mountains; and thou too art wont to desire such things very much. But this is altogether a mark of the most common sort of men, for it is in thy power whenever thou shalt choose to retire into thyself.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Take away thy opinion, and then there is taken away the complaint, 'I have been harmed.' Take away the complaint, 'I have been harmed,' and the harm is taken away.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Book V: Nature and Duty"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "In the morning when thou risest unwillingly, let this thought be present: I am rising to the work of a human being. Why then am I dissatisfied if I am going to do the things for which I exist and for which I was brought into the world?",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Such as are thy habitual thoughts, such also will be the character of thy mind; for the soul is dyed by the thoughts.",
                    ),
                ],
            },
        ],
    }
}

fn typography_guide_book() -> Book {
    Book {
        id: String::from("builtin:typography-guide"),
        title: String::from("Typography & Digital Reading"),
        author: String::from("K. Lindholm"),
        format: BookFormat::BuiltIn,
        source_path: None,
        accent_rgb: (15, 118, 110),
        chapters: vec![
            Chapter {
                title: String::from("Measure, Rhythm, and Leading"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Classical bookmakers discovered centuries ago that lines holding between fifty-five and seventy-five characters minimize eye fatigue. Shorter lines break phrasing into choppy fragments; longer lines cause readers to double-read the same row.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Leading — the vertical space from baseline to baseline — gives descenders and ascenders clean air. On screens, slightly more generous leading compensates for emissive light compared to reflected ink on cotton paper.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Light, Sepia, and Dark Contrast"),
                blocks: vec![
                    b(
                        BlockKind::Bullet,
                        "Light theme: crisp white sheet with deep slate ink for sunlit desks.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Sepia theme: warm parchment (#F8F2E4) and espresso ink (#3B2E22) that lowers blue-light glare.",
                    ),
                    b(
                        BlockKind::Bullet,
                        "Dark theme: low-glare twilight slate (#182132) with soft off-white type for evening reading.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Notice that pure #FFFFFF on pure #000000 creates halation for many readers; slightly softened ink and warm paper backgrounds remain comfortable for hours.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Opening EPUB, Markdown & Text"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "BookRead includes a native pure-Rust ZIP/DEFLATE and EPUB 2/3 parser. It reads META-INF/container.xml, follows the OPF manifest and spine reading order, decodes HTML entities, and extracts structured headings, paragraphs, quotes, and lists.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Markdown (.md) documents automatically split into chapters at top-level headings, while plain-text (.txt) books detect CHAPTER / PART headings or paginate cleanly into sections.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Keyboard Shortcuts & Tips"),
                blocks: vec![
                    b(BlockKind::Heading2, "Navigation & Reading"),
                    b(BlockKind::Bullet, "Up / Down or J / K: scroll line by line"),
                    b(BlockKind::Bullet, "Space / PageDown / PageUp: turn pages cleanly"),
                    b(BlockKind::Bullet, "N / P or Right / Left: next or previous chapter"),
                    b(BlockKind::Bullet, "Home / End: jump to top or bottom of chapter"),
                    b(BlockKind::Heading2, "Themes, Bookmarks & Search"),
                    b(BlockKind::Bullet, "T: cycle reading theme (Dark -> Sepia -> Light)"),
                    b(BlockKind::Bullet, "+ / - (or ] / [): increase or decrease font size"),
                    b(BlockKind::Bullet, "B: bookmark or unbookmark the current passage"),
                    b(BlockKind::Bullet, "S: toggle the left sidebar (focus reading mode)"),
                    b(BlockKind::Bullet, "/: focus in-book search; Enter jumps to next match"),
                    b(BlockKind::Bullet, "1 / 2 / 3: switch Chapters, Bookmarks, or Library tab"),
                ],
            },
        ],
    }
}

fn orbit_fable_book() -> Book {
    Book {
        id: String::from("builtin:orbit-fable"),
        title: String::from("The Little Lighthouse in Orbit"),
        author: String::from("H. Seo"),
        format: BookFormat::BuiltIn,
        source_path: None,
        accent_rgb: (157, 23, 77),
        chapters: vec![
            Chapter {
                title: String::from("The Seventh Beacon"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "별빛은 먼 바다의 등대처럼 조용히 길을 밝힌다. — Starlight lights the way as quietly as a distant lighthouse.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Far beyond the pale blue rim of the upper atmosphere drifted a brass-ribbed lantern station no larger than a village library. Its keeper, an apprentice cartographer named Min, wound the optical prism every morning at six hundred hours universal time.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Ships rarely passed through the seventh lane anymore, yet Min kept the lens polished and the logbook open. Somewhere between two asteroid shadows, a single pulse of amber light still meant home was real.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Letters Carried by Solar Wind"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "Once a month, a courier drone docked at the airlock with fresh tea leaves and a bundle of paper books printed in warm ink. Radio messages vanished as soon as the screen dimmed, but folded pages stayed warm beside the viewport.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Min pressed tiny copper clips onto favorite paragraphs so that, during eclipses, a thumb could find the exact sentence needed to wait out the dark.",
                    ),
                ],
            },
            Chapter {
                title: String::from("The Cartographer of Quiet Stars"),
                blocks: vec![
                    b(
                        BlockKind::Quote,
                        "To map a quiet sky is to notice what hurried travellers overlook.",
                    ),
                    b(
                        BlockKind::Paragraph,
                        "Between lamp shifts, Min drew star charts in the margins of old essays. Each margin note recorded both coordinates and weather: how bright the crescent Earth looked, and which chapter had kept the kettle company.",
                    ),
                ],
            },
            Chapter {
                title: String::from("Homeward Trajectory"),
                blocks: vec![
                    b(
                        BlockKind::Paragraph,
                        "When the relief vessel finally arrived after three winters, its captain found the lens gleaming, the log complete to the minute, and a shelf of four well-loved volumes waiting for the next keeper to open at chapter one.",
                    ),
                ],
            },
        ],
    }
}
