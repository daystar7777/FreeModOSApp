//! CiteVault — Preloaded 8-Paper Computer Science & AI Systems Library.

use alloc::{string::String, vec, vec::Vec};

use crate::model::{Collection, EntryType, PaperEntry, ReadStatus};

pub fn build_showcase_library() -> Vec<PaperEntry> {
    vec![
        PaperEntry {
            id: 1,
            entry_type: EntryType::InProceedings,
            citekey: String::from("vaswani2017attention"),
            title: String::from("Attention Is All You Need"),
            authors: String::from(
                "Vaswani, Ashish and Shazeer, Noam and Parmar, Niki and Uszkoreit, Jakob and Jones, Llion and Gomez, Aidan N. and Kaiser, Lukasz and Polosukhin, Illia",
            ),
            venue: String::from("NeurIPS"),
            year: 2017,
            volume: String::from("30"),
            pages: String::from("5998-6008"),
            doi: String::from("10.48550/arXiv.1706.03762"),
            url: String::from("https://arxiv.org/abs/1706.03762"),
            abstract_text: String::from(
                "Introduces the Transformer architecture based solely on multi-head scaled dot-product self-attention, eliminating recurrence and convolutions while achieving state-of-the-art sequence modeling throughput.",
            ),
            tags: vec![
                String::from("transformers"),
                String::from("attention"),
                String::from("llm"),
            ],
            collection: Collection::AiLlms,
            status: ReadStatus::Done,
            starred: true,
            notes: String::from(
                "Key insight: O(1) sequential path length across tokens via multi-head attention and sinusoidal positional encodings.",
            ),
        },
        PaperEntry {
            id: 2,
            entry_type: EntryType::InProceedings,
            citekey: String::from("klein2009sel4"),
            title: String::from("{seL4}: Formal Verification of an {OS} Kernel"),
            authors: String::from(
                "Klein, Gerwin and Elphinstone, Kevin and Heiser, Gernot and Andronick, June and Cock, David and Derrin, Philip and Elkaduwe, Dhammika and Engelhardt, Kai and Kolanski, Rafal and Norrish, Michael",
            ),
            venue: String::from("SOSP"),
            year: 2009,
            volume: String::new(),
            pages: String::from("207-220"),
            doi: String::from("10.1145/1629575.1629596"),
            url: String::from("https://sel4.systems/Info/Docs/seL4-SOSP-2009.pdf"),
            abstract_text: String::from(
                "Presents the first complete machine-checked functional correctness proof of a general-purpose microkernel from an abstract Isabelle/HOL specification down to its C implementation.",
            ),
            tags: vec![
                String::from("microkernel"),
                String::from("formal-verification"),
                String::from("os"),
            ],
            collection: Collection::OsSystems,
            status: ReadStatus::Done,
            starred: true,
            notes: String::from(
                "Capability-based isolation with ~8,700 SLOC C kernel verified end-to-end; strong blueprint for FreeModOS capability handles.",
            ),
        },
        PaperEntry {
            id: 3,
            entry_type: EntryType::Article,
            citekey: String::from("jung2018rustbelt"),
            title: String::from("{RustBelt}: Securing the Foundations of the Rust Programming Language"),
            authors: String::from(
                "Jung, Ralf and Jourdan, Jacques-Henri and Krebbers, Robbert and Dreyer, Derek",
            ),
            venue: String::from("Proc. ACM Program. Lang. (POPL)"),
            year: 2018,
            volume: String::from("2"),
            pages: String::from("66:1-66:34"),
            doi: String::from("10.1145/3158154"),
            url: String::from("https://plv.mpi-sws.org/rustbelt/popl18/"),
            abstract_text: String::from(
                "Establishes a semantic soundness framework in Iris/Coq proving that Rust's ownership and lifetime type system guarantees memory safety and data-race freedom even when encapsulating unsafe standard library primitives.",
            ),
            tags: vec![
                String::from("rust"),
                String::from("memory-safety"),
                String::from("formal-verification"),
            ],
            collection: Collection::Security,
            status: ReadStatus::Reading,
            starred: true,
            notes: String::from(
                "Proves Arc, Mutex, and RefCell sound under Interior Mutability invariants; essential reference for no_std kernel safety.",
            ),
        },
        PaperEntry {
            id: 4,
            entry_type: EntryType::Misc,
            citekey: String::from("nist2024mldsa"),
            title: String::from("Module-Lattice-Based Digital Signature Standard ({ML-DSA} / {FIPS} 204)"),
            authors: String::from(
                "{NIST} and Ducas, Leo and Kiltz, Eike and Lepoint, Tancrede and Lyubashevsky, Vadim and Schwabe, Peter and Seiler, Gregor and Stehle, Damien",
            ),
            venue: String::from("NIST FIPS 204"),
            year: 2024,
            volume: String::new(),
            pages: String::from("1-64"),
            doi: String::from("10.6028/NIST.FIPS.204"),
            url: String::from("https://csrc.nist.gov/pubs/fips/204/final"),
            abstract_text: String::from(
                "Standardizes ML-DSA (derived from CRYSTALS-Dilithium) for quantum-resistant digital signatures over Module-LWE and Module-SIS lattices across security categories 2, 3, and 5.",
            ),
            tags: vec![
                String::from("post-quantum"),
                String::from("cryptography"),
                String::from("security"),
            ],
            collection: Collection::Security,
            status: ReadStatus::Reading,
            starred: true,
            notes: String::from(
                "ML-DSA-65 balances compact verification with strong post-quantum security for OS package signing (.fmp manifests).",
            ),
        },
        PaperEntry {
            id: 5,
            entry_type: EntryType::Article,
            citekey: String::from("jumper2021alphafold"),
            title: String::from("Highly Accurate Protein Structure Prediction with {AlphaFold}"),
            authors: String::from(
                "Jumper, John and Evans, Richard and Pritzel, Alexander and Green, Tim and Figurnov, Michael and Ronneberger, Olaf and Tunyasuvunakool, Kathryn and Bates, Russ and Zidek, Augustin and Hassabis, Demis",
            ),
            venue: String::from("Nature"),
            year: 2021,
            volume: String::from("596"),
            pages: String::from("583-589"),
            doi: String::from("10.1038/s41586-021-03819-2"),
            url: String::from("https://www.nature.com/articles/s41586-021-03819-2"),
            abstract_text: String::from(
                "Demonstrates atomic-accuracy 3D protein structure prediction from amino acid sequences using Evoformer pair representations and equivariant Invariant Point Attention.",
            ),
            tags: vec![
                String::from("attention"),
                String::from("deep-learning"),
                String::from("ai"),
            ],
            collection: Collection::AiLlms,
            status: ReadStatus::Done,
            starred: false,
            notes: String::from(
                "Triangle multiplicative updates enforce geometric consistency in residue pair representations.",
            ),
        },
        PaperEntry {
            id: 6,
            entry_type: EntryType::Book,
            citekey: String::from("hipp2020sqlite"),
            title: String::from("{SQLite}: Small, Fast, Reliable Embedded {SQL} Database Architecture"),
            authors: String::from("Hipp, D. Richard"),
            venue: String::from("SQLite Architecture Monograph"),
            year: 2020,
            volume: String::new(),
            pages: String::from("1-42"),
            doi: String::from("10.5281/zenodo.3905120"),
            url: String::from("https://www.sqlite.org/arch.html"),
            abstract_text: String::from(
                "Details the single-file cross-platform B-tree pager, write-ahead logging (WAL), virtual database engine bytecode compiler, and 100% MC/DC test discipline behind SQLite.",
            ),
            tags: vec![
                String::from("storage"),
                String::from("btree"),
                String::from("os"),
            ],
            collection: Collection::OsSystems,
            status: ReadStatus::Unread,
            starred: false,
            notes: String::from(
                "Review WAL atomic commit checksum design and single-file archival format guarantees.",
            ),
        },
        PaperEntry {
            id: 7,
            entry_type: EntryType::InProceedings,
            citekey: String::from("ongaro2014raft"),
            title: String::from("In Search of an Understandable Consensus Algorithm ({Raft})"),
            authors: String::from("Ongaro, Diego and Ousterhout, John"),
            venue: String::from("USENIX ATC"),
            year: 2014,
            volume: String::new(),
            pages: String::from("305-319"),
            doi: String::from("10.5555/2643634.2643666"),
            url: String::from("https://raft.github.io/raft.pdf"),
            abstract_text: String::from(
                "Decomposes replicated state machine consensus into leader election, log replication, and safety invariants to achieve equivalent fault tolerance to Multi-Paxos with stronger comprehensibility.",
            ),
            tags: vec![
                String::from("consensus"),
                String::from("distributed"),
                String::from("os"),
            ],
            collection: Collection::OsSystems,
            status: ReadStatus::Done,
            starred: true,
            notes: String::from(
                "Log Matching Property + Leader Completeness keep term transitions clean and auditable.",
            ),
        },
        PaperEntry {
            id: 8,
            entry_type: EntryType::Article,
            citekey: String::from("bayer1972btree"),
            title: String::from("Organization and Maintenance of Large Ordered Indexes"),
            authors: String::from("Bayer, Rudolf and McCreight, Edward M."),
            venue: String::from("Acta Informatica"),
            year: 1972,
            volume: String::from("1"),
            pages: String::from("173-189"),
            doi: String::from("10.1007/BF00288683"),
            url: String::from("https://link.springer.com/article/10.1007/BF00288683"),
            abstract_text: String::from(
                "Introduces balanced multi-way B-trees optimized for block-oriented secondary storage, guaranteeing logarithmic lookup, insertion, and deletion with >=50% page occupancy.",
            ),
            tags: vec![
                String::from("btree"),
                String::from("storage"),
                String::from("algorithms"),
            ],
            collection: Collection::OsSystems,
            status: ReadStatus::Unread,
            starred: false,
            notes: String::from(
                "Foundational disk-block index structure underlying modern filesystems and embedded databases.",
            ),
        },
    ]
}
