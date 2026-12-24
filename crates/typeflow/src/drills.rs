//! Curated practice passages, coding snippets, and starter custom drills.

use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Prose = 0,
    Rust = 1,
    Python = 2,
    Custom = 3,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Prose,
        Category::Rust,
        Category::Python,
        Category::Custom,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Category::Prose),
            1 => Some(Category::Rust),
            2 => Some(Category::Python),
            3 => Some(Category::Custom),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Category::Prose => "Prose",
            Category::Rust => "Rust",
            Category::Python => "Python",
            Category::Custom => "Custom",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Category::Prose => "PROSE",
            Category::Rust => "RUST",
            Category::Python => "PYTHON",
            Category::Custom => "CUSTOM",
        }
    }

    pub const fn is_code(self) -> bool {
        matches!(self, Category::Rust | Category::Python)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationMode {
    Sec15 = 0,
    Sec30 = 1,
    Sec60 = 2,
    Full = 3,
}

impl DurationMode {
    pub const ALL: [DurationMode; 4] = [
        DurationMode::Sec15,
        DurationMode::Sec30,
        DurationMode::Sec60,
        DurationMode::Full,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(DurationMode::Sec15),
            1 => Some(DurationMode::Sec30),
            2 => Some(DurationMode::Sec60),
            3 => Some(DurationMode::Full),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            DurationMode::Sec15 => "15s",
            DurationMode::Sec30 => "30s",
            DurationMode::Sec60 => "60s",
            DurationMode::Full => "Full",
        }
    }

    pub const fn limit_secs(self) -> Option<u32> {
        match self {
            DurationMode::Sec15 => Some(15),
            DurationMode::Sec30 => Some(30),
            DurationMode::Sec60 => Some(60),
            DurationMode::Full => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Drill {
    pub title: String,
    pub subtitle: String,
    pub text: String,
    pub user_created: bool,
}

pub struct StaticDrill {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub text: &'static str,
}

pub const PROSE_DRILLS: &[StaticDrill] = &[
    StaticDrill {
        title: "The Art of Flow",
        subtitle: "Clean cadence & common words",
        text: "The quiet rhythm of steady typing turns deliberate practice into calm focus and clean speed. Every accurate keystroke builds lasting muscle memory across the home row, helping ideas move smoothly from thought to screen without hesitation or friction.",
    },
    StaticDrill {
        title: "Composable Systems",
        subtitle: "Software engineering essay",
        text: "Clear software grows from small parts that do one job well and connect through honest interfaces. When every boundary stays simple and readable, teams spend less time hunting surprises and more time crafting reliable tools for real people.",
    },
    StaticDrill {
        title: "Deep Focus Studio",
        subtitle: "Attention & craft prose",
        text: "Deep work rewards patience when background noise fades into silence. Instead of chasing frantic bursts, keep your shoulders relaxed, read two words ahead, and let smooth timing carry your accuracy above ninety eight percent.",
    },
    StaticDrill {
        title: "Orbital Mechanics",
        subtitle: "Science & astronomy prose",
        text: "High above the atmosphere, satellites glide along curved paths balanced between forward velocity and gravity. Ground stations track each pass with microsecond precision, exchanging telemetry packets before the horizon closes again.",
    },
    StaticDrill {
        title: "Typography & Craft",
        subtitle: "Design & legibility prose",
        text: "Good typography invites the eye across a page without calling attention to itself. Generous spacing, crisp contrast, and balanced proportions transform plain text into a calm workspace where complex thoughts feel effortless to read.",
    },
];

pub const RUST_DRILLS: &[StaticDrill] = &[
    StaticDrill {
        title: "Iterator Pipeline",
        subtitle: "Zero-cost slice filtering",
        text: "fn top_scores(vals: &[u32], limit: usize) -> Vec<u32> {\n  let mut out: Vec<u32> = vals.iter().copied().filter(|&v| v >= 50).collect();\n  out.sort_unstable_by(|a, b| b.cmp(a));\n  out.truncate(limit);\n  out\n}",
    },
    StaticDrill {
        title: "Result Combinators",
        subtitle: "Safe port parser",
        text: "fn parse_port(raw: &str) -> Result<u16, &'static str> {\n  let port: u16 = raw.trim().parse().map_err(|_| \"invalid port\")?;\n  if port == 0 {\n    return Err(\"port must be nonzero\");\n  }\n  Ok(port)\n}",
    },
    StaticDrill {
        title: "Ring Buffer Push",
        subtitle: "Fixed-capacity no_std queue",
        text: "impl<T: Copy, const N: usize> Ring<T, N> {\n  pub fn push(&mut self, item: T) -> bool {\n    if self.len == N { return false; }\n    self.buf[(self.head + self.len) % N] = item;\n    self.len += 1;\n    true\n  }\n}",
    },
    StaticDrill {
        title: "Binary Search",
        subtitle: "Lower-bound index lookup",
        text: "fn lower_bound(xs: &[i32], target: i32) -> usize {\n  let (mut lo, mut hi) = (0, xs.len());\n  while lo < hi {\n    let mid = lo + (hi - lo) / 2;\n    if xs[mid] < target { lo = mid + 1; } else { hi = mid; }\n  }\n  lo\n}",
    },
    StaticDrill {
        title: "Enum State Machine",
        subtitle: "Pattern matching transitions",
        text: "fn next_phase(phase: Phase, done: bool) -> Phase {\n  match (phase, done) {\n    (Phase::Ready, _) => Phase::Running,\n    (Phase::Running, true) => Phase::Finished,\n    (state, _) => state,\n  }\n}",
    },
];

pub const PYTHON_DRILLS: &[StaticDrill] = &[
    StaticDrill {
        title: "Sliding Window Avg",
        subtitle: "Clean sequence aggregation",
        text: "def moving_avg(nums, k):\n  if k <= 0 or k > len(nums):\n    return []\n  total = sum(nums[:k])\n  out = [total / k]\n  for i in range(k, len(nums)):\n    total += nums[i] - nums[i - k]\n    out.append(total / k)\n  return out",
    },
    StaticDrill {
        title: "Graph BFS Traversal",
        subtitle: "Deque shortest path visit",
        text: "from collections import deque\n\ndef bfs(graph, start):\n  seen = {start}\n  queue = deque([start])\n  order = []\n  while queue:\n    node = queue.popleft()\n    order.append(node)\n    for nxt in graph.get(node, ()):\n      if nxt not in seen:\n        seen.add(nxt)\n        queue.append(nxt)\n  return order",
    },
    StaticDrill {
        title: "Word Frequency Top-K",
        subtitle: "Dict counting & sorting",
        text: "def top_words(text, limit=5):\n  counts = {}\n  for word in text.lower().split():\n    counts[word] = counts.get(word, 0) + 1\n  ranked = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))\n  return ranked[:limit]",
    },
    StaticDrill {
        title: "Dataclass Filter",
        subtitle: "Typed record comprehension",
        text: "from dataclasses import dataclass\n\n@dataclass\nclass Run:\n  mode: str\n  wpm: int\n  acc: float\n\ndef fast_runs(runs, floor=70):\n  return [r for r in runs if r.wpm >= floor and r.acc >= 95.0]",
    },
    StaticDrill {
        title: "Grid Path Counter",
        subtitle: "Dynamic programming table",
        text: "def count_paths(rows, cols):\n  dp = [1] * cols\n  for _ in range(1, rows):\n    for c in range(1, cols):\n      dp[c] += dp[c - 1]\n  return dp[-1]",
    },
];

pub const DEFAULT_CUSTOM_DRILLS: &[StaticDrill] = &[
    StaticDrill {
        title: "Home Row Flow",
        subtitle: "Finger independence & balance",
        text: "asdf jkl; fjdk slaj ghfj dksla fall glad flask salad flash dash half ask dad lad sad jade lake sake fake fade",
    },
    StaticDrill {
        title: "Brackets & Operators",
        subtitle: "Code punctuation sprint",
        text: "fn(x) => [a + b] != {c * d} && (e >= f) || g_0; map[key] = val ?? fallback; let ptr = &mut buf[0..len];",
    },
    StaticDrill {
        title: "Numbers & Telemetry",
        subtitle: "Top-row digits & symbols",
        text: "1024 + 2048 = 3072; 4096 / 64 = 64; 98.5% - 12.3% = 86.2%; port 8080 -> 443; latency 14ms @ 60Hz.",
    },
];

pub const QUICK_TEMPLATES: &[(&str, &str)] = &[
    (
        "Pangram Sprint",
        "the quick brown fox jumps over the lazy dog while five boxing wizards jump quickly and pack my box with five dozen liquor jugs",
    ),
    (
        "Rust Closures",
        "let total: i32 = items.iter().filter(|x| x.active).map(|x| x.weight * 2).sum();",
    ),
    (
        "Symbol Mix",
        "const MASK: u32 = (1 << 16) - 1; arr[i] = (a & b) | (c ^ d); // ok != err",
    ),
];

/// Converts a prose passage to Monkeytype-style clean lowercase without punctuation
/// when `punct_enabled == false`, or preserves original casing/punctuation when `true`.
pub fn format_prose_text(raw: &str, punct_enabled: bool) -> String {
    if punct_enabled {
        return normalize_drill_text(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if (ch == ' ' || ch == '\n' || ch == '\t' || ch == '-') && !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() {
        String::from("the quick brown fox jumps over the lazy dog")
    } else {
        out
    }
}

/// Sanitizes arbitrary drill text to printable ASCII + LF so every character can be
/// typed cleanly on a standard US keyboard without dead keys or invisible control bytes.
pub fn normalize_drill_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\r' => {}
            '\t' => out.push_str("  "),
            '\n' => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            ' '..='~' => out.push(ch),
            _ => {}
        }
    }
    while out.ends_with('\n') || out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn build_default_custom_drills() -> Vec<Drill> {
    DEFAULT_CUSTOM_DRILLS
        .iter()
        .map(|d| Drill {
            title: String::from(d.title),
            subtitle: String::from(d.subtitle),
            text: String::from(d.text),
            user_created: false,
        })
        .collect()
}
