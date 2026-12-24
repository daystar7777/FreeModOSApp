//! Built-in authentic RSS 2.0 and Atom 1.0 starter feeds parsed through the live XML engine.

pub struct SampleFeedSpec {
    pub url: &'static str,
    pub category: &'static str,
    pub accent_rgb: u32,
    pub xml: &'static str,
}

pub const QUICK_PRESET_FEEDS: [(&str, &str); 3] = [
    ("Rust Blog", "https://blog.rust-lang.org/feed.xml"),
    ("Hacker News", "https://hnrss.org/frontpage"),
    ("LWN.net", "https://lwn.net/headlines/rss"),
];

pub const SAMPLE_FEEDS: [SampleFeedSpec; 5] = [
    SampleFeedSpec {
        url: "https://freemodos.org/blog/atom.xml",
        category: "OS & Kernel",
        accent_rgb: 0x38BDF8,
        xml: r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>FreeModOS Engineering</title>
  <subtitle>Microkernel architecture, native uitk desktop apps, and hybrid post-quantum packaging</subtitle>
  <link href="https://freemodos.org/blog" rel="alternate"/>
  <entry>
    <id>urn:freemodos:post:2026-12-24-uitk-apps</id>
    <title>Building Zero-Float Native Desktop Apps with uitk and Shared Memory Surfaces</title>
    <link href="https://freemodos.org/blog/native-uitk-apps" rel="alternate"/>
    <published>2026-12-24T09:30:00Z</published>
    <author><name>Mina Park</name></author>
    <category term="uitk"/>
    <category term="Rust"/>
    <category term="Graphics"/>
    <summary>How FreeModOS renders crisp 60fps desktop interfaces in freestanding no_std Rust using explicit-stride SHM pools and integer-only anti-aliased widgets.</summary>
    <content type="html"><![CDATA[
      <p>Native FreeModOS desktop applications compile directly to <code>x86_64-unknown-none</code> without libc or floating-point dependencies. Each window communicates with the compositor over a capability-scoped IPC channel and paints into a page-aligned shared-memory pixel pool.</p>
      <p>By pairing explicit damage rectangles with the compositor's <code>FRAME_DONE</code> credit barrier, apps stay tear-free and consume zero CPU while idle. Text rendering uses baked FreeModOS Sans bitmap strikes with full Unicode and Korean fallback.</p>
      <blockquote>Clean separation between pure engine logic and the bare-metal uitk presentation layer lets every parser and state machine run full host unit tests in milliseconds.</blockquote>
      <ul>
        <li>Deterministic layout and hit-testing verified on macOS host before cross-compiling</li>
        <li>Adaptive color palettes driven live by desktop theme broadcasts</li>
        <li>Offline-first local persistence under /home/.appdata/&lt;id&gt;</li>
      </ul>
    ]]></content>
  </entry>
  <entry>
    <id>urn:freemodos:post:2026-12-21-hybrid-fmp</id>
    <title>Hybrid Ed25519 + ML-DSA-65 Signing for FreeModOS App Store Packages</title>
    <link href="https://freemodos.org/blog/hybrid-fmp-signing" rel="alternate"/>
    <published>2026-12-21T14:15:00Z</published>
    <author><name>Daniel Cho</name></author>
    <category term="Security"/>
    <category term="PQC"/>
    <summary>Why every .fmp package carries both classical Ed25519 and post-quantum ML-DSA-65 signatures verified prior to installation.</summary>
    <content type="html"><![CDATA[
      <p>Every package published to the FreeModOS App Store uses the compact <code>.fmp</code> bundle format with strict path validation, declared capability lists, and dual cryptographic signatures.</p>
      <p>Classical Ed25519 provides battle-tested verification speed while NIST-standardized ML-DSA-65 protects package integrity against future quantum adversaries. Capabilities such as <code>home-files</code> and <code>network</code> are declared explicitly in the manifest so users always know what an app can touch.</p>
    ]]></content>
  </entry>
  <entry>
    <id>urn:freemodos:post:2026-12-18-ipc-channels</id>
    <title>Inside the Capability-Based IPC Channels Powering netsrv and compsrv</title>
    <link href="https://freemodos.org/blog/capability-ipc" rel="alternate"/>
    <published>2026-12-18T11:00:00Z</published>
    <author><name>Sora Kim</name></author>
    <category term="Microkernel"/>
    <category term="IPC"/>
    <summary>A tour of wait_any event loops, bounded timeouts, and shared-memory section passing across isolated user services.</summary>
    <content type="html"><![CDATA[
      <p>Rather than exposing global sockets or raw framebuffers to user processes, FreeModOS hands each application explicit connector descriptors at spawn time. Graphics live on FD 3 and networking on FD 5.</p>
      <p>Clients attach a shared-memory buffer once, then exchange compact 256-byte RPC headers. Monotonic deadline waits ensure that an unreachable remote server can never wedge a desktop event loop.</p>
    ]]></content>
  </entry>
</feed>"#,
    },
    SampleFeedSpec {
        url: "https://rustsystems.example/rss.xml",
        category: "Programming",
        accent_rgb: 0xF59E0B,
        xml: r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/">
  <channel>
    <title>Rust Systems Digest</title>
    <link>https://rustsystems.example</link>
    <description>Practical patterns for no_std Rust, allocators, parsers, and systems UI.</description>
    <item>
      <title>Writing Panic-Free XML &amp; Syndication Parsers in no_std Rust</title>
      <link>https://rustsystems.example/posts/panic-free-xml</link>
      <guid>rustsys-2026-12-23-xml</guid>
      <pubDate>Wed, 23 Dec 2026 16:40:00 GMT</pubDate>
      <dc:creator>Elena Vance</dc:creator>
      <category>Rust</category>
      <category>Parsers</category>
      <description>How to parse real-world RSS 2.0, Atom 1.0, and OPML feeds safely without regex crates or panic paths.</description>
      <content:encoded><![CDATA[
        <p>Syndication feeds in the wild mix XML namespaces, CDATA blocks, escaped HTML fragments, and quirky date formats. Yet a remarkably compact pure-Rust parser can handle RSS 2.0, Atom 1.0, and OPML 2.0 reliably with zero external dependencies.</p>
        <p>The key is treating every slice operation defensively, decoding numeric and named HTML entities in a single pass, and normalizing block tags like paragraphs, lists, and blockquotes into clean plain text.</p>
        <ul>
          <li>Always strip script and style tags before rendering feed HTML</li>
          <li>Deduplicate incoming entries by guid first, then canonical link</li>
          <li>Keep read and starred flags intact across feed refreshes</li>
        </ul>
      ]]></content:encoded>
    </item>
    <item>
      <title>Zero-Allocation Pixel Blending &amp; Rounded Rectangles with Integer Math</title>
      <link>https://rustsystems.example/posts/integer-blending</link>
      <guid>rustsys-2026-12-20-blend</guid>
      <pubDate>Sun, 20 Dec 2026 10:20:00 GMT</pubDate>
      <dc:creator>Marcus Lind</dc:creator>
      <category>Graphics</category>
      <category>Performance</category>
      <description>Replacing floating-point alpha blending with exact shift-based div255 rounding and SIMD span fills.</description>
      <content:encoded><![CDATA[
        <p>When targeting freestanding kernels or soft-float ABIs, eliminating floating-point instructions simplifies context switches and avoids compiler surprises.</p>
        <p>Using <code>(x + 128 + ((x + 128) &gt;&gt; 8)) &gt;&gt; 8</code> reproduces exact rounded division by 255 across the entire 8-bit channel domain. Combined with integer square roots for rounded-rectangle corners, UI chrome remains sharp and fast.</p>
      ]]></content:encoded>
    </item>
    <item>
      <title>Designing Offline-First Local State Files That Never Corrupt</title>
      <link>https://rustsystems.example/posts/atomic-local-state</link>
      <guid>rustsys-2026-12-16-state</guid>
      <pubDate>Wed, 16 Dec 2026 08:00:00 GMT</pubDate>
      <dc:creator>Kenji Sato</dc:creator>
      <category>Storage</category>
      <category>Reliability</category>
      <description>Write-temp-then-rename patterns, line-escaped records, and graceful recovery when files are missing.</description>
      <content:encoded><![CDATA[
        <p>Desktop utilities should launch cleanly on a fresh user profile even when their appdata directory does not exist yet. Creating directories lazily and tolerating ENOENT guarantees zero first-run crashes.</p>
        <p>By writing serialized records to a temporary sibling file and atomically renaming it into place, sudden power loss leaves either the previous complete cache or the newly flushed snapshot.</p>
      ]]></content:encoded>
    </item>
  </channel>
</rss>"#,
    },
    SampleFeedSpec {
        url: "https://kernelweekly.example/feed.xml",
        category: "Systems",
        accent_rgb: 0x34D399,
        xml: r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>Kernel &amp; Hardware Weekly</title>
    <link>https://kernelweekly.example</link>
    <description>Low-level engineering stories across virtual displays, storage queues, and memory isolation.</description>
    <item>
      <title>VirtIO-GPU Scanouts and Multi-Monitor Layout Scaling Explained</title>
      <link>https://kernelweekly.example/virtio-gpu-scanouts</link>
      <guid>kw-2026-12-22-virtio</guid>
      <pubDate>Tue, 22 Dec 2026 12:00:00 GMT</pubDate>
      <dc:creator>Hannah Brooks</dc:creator>
      <category>VirtIO</category>
      <category>Display</category>
      <description><![CDATA[
        <p>Virtual display adapters let guest operating systems test high-DPI modesetting, damage tracking, and multi-monitor positioning under QEMU with predictable timing.</p>
        <p>Explicit dirty-rect flushes dramatically reduce host-to-guest pixel copies when only a single toolbar button or scrollbar moves on screen.</p>
      ]]></description>
    </item>
    <item>
      <title>Why Chunked Transfer Encoding Still Trips Up Embedded HTTP Clients</title>
      <link>https://kernelweekly.example/http-chunked-pitfalls</link>
      <guid>kw-2026-12-19-chunked</guid>
      <pubDate>Sat, 19 Dec 2026 19:05:00 GMT</pubDate>
      <dc:creator>Omar Haddad</dc:creator>
      <category>Networking</category>
      <category>HTTP</category>
      <description><![CDATA[
        <p>Many news blogs and syndication hubs serve dynamic RSS feeds with <code>Transfer-Encoding: chunked</code> and omit <code>Content-Length</code> altogether.</p>
        <p>A streaming state-machine decoder that validates hex sizes, chunk extensions, and terminating zero chunks prevents truncated feeds and bounds memory growth tightly.</p>
      ]]></description>
    </item>
    <item>
      <title>NVMe Submission Queues and Latency-Bounded Background I/O</title>
      <link>https://kernelweekly.example/nvme-queues</link>
      <guid>kw-2026-12-14-nvme</guid>
      <pubDate>Mon, 14 Dec 2026 07:30:00 GMT</pubDate>
      <dc:creator>Hannah Brooks</dc:creator>
      <category>Storage</category>
      <category>NVMe</category>
      <description><![CDATA[
        <p>Modern NVMe controllers expose parallel ring buffers directly in host memory, enabling lock-free submission and completion processing per CPU core.</p>
        <p>Even desktop workloads benefit: opening hundreds of small cached documents stays instantaneous when metadata reads do not stall behind large sequential writes.</p>
      ]]></description>
    </item>
  </channel>
</rss>"#,
    },
    SampleFeedSpec {
        url: "https://openweb.example/atom.xml",
        category: "Internet",
        accent_rgb: 0xA78BFA,
        xml: r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Open Web &amp; Syndication</title>
  <subtitle>Independent publishing, RSS 2.0, Atom 1.0, and OPML portability</subtitle>
  <link href="https://openweb.example" rel="alternate"/>
  <entry>
    <id>urn:openweb:2026-12-23-calm-reading</id>
    <title>The Quiet Renaissance of Chronological RSS Reading</title>
    <link href="https://openweb.example/calm-rss-reading" rel="alternate"/>
    <published>2026-12-23T08:00:00Z</published>
    <author><name>Clara Lin</name></author>
    <category term="RSS"/>
    <category term="Open Web"/>
    <summary>No engagement algorithms, no tracking pixels, and full local ownership of your reading list.</summary>
    <content type="html"><![CDATA[
      <p>Unlike algorithmic timelines engineered to maximize screen time, an RSS reader puts you back in charge. You choose the authors, release notes, and journals you care about, and everything arrives in clear chronological order.</p>
      <p>When you finish reading the unread items in your sidebar, the inbox reaches zero &mdash; a natural stopping point that respects your attention.</p>
      <blockquote>Your subscriptions belong in a portable OPML file on your own computer, ready to export or back up at any time.</blockquote>
    ]]></content>
  </entry>
  <entry>
    <id>urn:openweb:2026-12-19-opml-portability</id>
    <title>OPML 2.0 in Practice: Keeping Your Feed List Portable Forever</title>
    <link href="https://openweb.example/opml-portability" rel="alternate"/>
    <published>2026-12-19T15:20:00Z</published>
    <author><name>Tomasz Nowak</name></author>
    <category term="OPML"/>
    <category term="Standards"/>
    <summary>One tiny XML file captures every feed URL, title, website link, and folder category across readers.</summary>
    <content type="html"><![CDATA[
      <p>OPML (Outline Processor Markup Language) has served as the universal interchange format for feed readers for more than two decades.</p>
      <p>Click Export OPML in the toolbar to save your current subscription tree to <code>/home/.appdata/rssreader/subscriptions.opml</code>, or import an existing OPML file to merge new feeds without duplicates.</p>
    ]]></content>
  </entry>
  <entry>
    <id>urn:openweb:2026-12-15-atom-vs-rss</id>
    <title>RSS 2.0 vs Atom 1.0: Practical Differences for Feed Readers</title>
    <link href="https://openweb.example/atom-vs-rss" rel="alternate"/>
    <published>2026-12-15T13:10:00Z</published>
    <author><name>Clara Lin</name></author>
    <category term="Atom"/>
    <category term="Specs"/>
    <summary>Comparing pubDate vs ISO-8601 updated timestamps, content:encoded vs typed content elements, and link relations.</summary>
    <content type="html"><![CDATA[
      <p>RSS 2.0 uses <code>&lt;channel&gt;</code> and <code>&lt;item&gt;</code> elements with RFC-2822 dates, while Atom 1.0 (RFC 4287) standardizes on <code>&lt;feed&gt;</code>, <code>&lt;entry&gt;</code>, ISO-8601 timestamps, and explicit <code>rel="alternate"</code> links.</p>
      <p>Supporting both formats seamlessly ensures compatibility with everything from personal static blogs to GitHub release feeds and engineering journals.</p>
    ]]></content>
  </entry>
</feed>"#,
    },
    SampleFeedSpec {
        url: "https://scibrief.example/rss.xml",
        category: "Science",
        accent_rgb: 0xFB7185,
        xml: r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>Science &amp; Computing Brief</title>
    <link>https://scibrief.example</link>
    <description>Concise dispatches from cryptography, formal methods, and computing research.</description>
    <item>
      <title>Lattice Cryptography Enters Mainstream Software Distribution</title>
      <link>https://scibrief.example/lattice-software-signing</link>
      <guid>sci-2026-12-22-lattice</guid>
      <pubDate>Tue, 22 Dec 2026 06:45:00 GMT</pubDate>
      <dc:creator>Dr. Priya Nair</dc:creator>
      <category>Cryptography</category>
      <category>Research</category>
      <description><![CDATA[
        <p>Module-lattice signature schemes like ML-DSA (FIPS 204) offer fast verification times and compact security proofs based on hard lattice problems.</p>
        <p>Pairing ML-DSA with Ed25519 in hybrid signatures protects long-lived operating system updates without giving up classical cryptographic guarantees.</p>
      ]]></description>
    </item>
    <item>
      <title>Formal Verification Finds Subtle Ring-Buffer Edge Cases Before Silicon</title>
      <link>https://scibrief.example/formal-ring-buffers</link>
      <guid>sci-2026-12-17-formal</guid>
      <pubDate>Thu, 17 Dec 2026 18:00:00 GMT</pubDate>
      <dc:creator>Prof. Leo Martin</dc:creator>
      <category>Verification</category>
      <category>Hardware</category>
      <description><![CDATA[
        <p>Model checkers and property-based tests routinely uncover wrap-around bugs in concurrent queues that survive millions of random benchmark runs.</p>
        <p>Expressing protocol invariants as executable unit tests keeps both firmware and desktop software resilient across refactors.</p>
      ]]></description>
    </item>
    <item>
      <title>Low-Power Optical Interconnects Shrink Data Center Tail Latency</title>
      <link>https://scibrief.example/optical-interconnects</link>
      <guid>sci-2026-12-12-optics</guid>
      <pubDate>Sat, 12 Dec 2026 11:30:00 GMT</pubDate>
      <dc:creator>Dr. Priya Nair</dc:creator>
      <category>Photonics</category>
      <category>Systems</category>
      <description><![CDATA[
        <p>Co-packaged silicon photonics bring optical modulation millimeters away from compute dies, slashing energy per bit while extending high-bandwidth reach across racks.</p>
        <p>Simpler thermal budgets also pave the way for quieter, cooler local workstation clusters.</p>
      ]]></description>
    </item>
  </channel>
</rss>"#,
    },
];
