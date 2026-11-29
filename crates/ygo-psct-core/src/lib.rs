pub mod archetype;
pub mod board_aura;
pub mod board_route;
pub mod chunker;
pub mod db;
pub mod entity_query;
pub mod fuzzy;
pub mod gist;
pub mod lexer;
pub mod ner;
pub mod parser;
pub mod pool_filter;
pub mod query;
pub mod rate_limiter;
pub mod requirements;
pub mod splitter;
pub mod svg_card;
pub mod types;
#[cfg(not(target_arch = "wasm32"))]
pub mod visual_audit;
pub mod visualizer;
pub mod yugilife;
#[cfg(not(target_arch = "wasm32"))]
mod yugilife_s10_data;

use crate::db::CardIndex;
use crate::lexer::tokenize_psct;
use crate::ner::annotate_blocks_with_tokens;
use crate::splitter::split_card_text_with_tokens;
use crate::types::{CardData, CardDocument, CardType};
use crate::visualizer::populate_visual_steps_with_tokens;

/// Runs the full 3-pass PSCT compiler pipeline over `raw_text`:
/// - Pass 1 (`splitter.rs`): Pendulum dual-box separation, quote/paren-safe sentence segmentation,
///   OCG `① ② ③` effect numbering, continuation sentence grouping, and modal `●` bullets.
/// - Pass 2 (`parser.rs`): Condition (`:`), Cost/Target (`;`), and PSCT conjunction sub-clauses.
/// - Pass 3 (`ner.rs` & `visualizer.rs`): `aho-corasick` (`MatchKind::LeftmostLongest`) + lookahead
///   entity disambiguation, `CardQuery` extraction, and `VisualStep` mechanic frame extraction.
pub fn compile_card_text(
    raw_text: &str,
    card_type: Option<CardType>,
    index: Option<&CardIndex>,
) -> CardDocument {
    let all_tokens = tokenize_psct(raw_text);
    let (pendulum_blocks, monster_blocks) =
        split_card_text_with_tokens(raw_text, &all_tokens, card_type);
    let mut doc = CardDocument {
        raw_text: raw_text.to_string(),
        pendulum_blocks,
        monster_blocks,
        unclassified_warnings: Vec::new(),
    };
    annotate_blocks_with_tokens(
        raw_text,
        &mut doc.pendulum_blocks,
        &mut doc.monster_blocks,
        &all_tokens,
        index,
    );
    populate_visual_steps_with_tokens(
        raw_text,
        &mut doc.pendulum_blocks,
        &mut doc.monster_blocks,
        &all_tokens,
        card_type,
        index,
    );
    doc
}

/// Compiles a `CardData` entry using its `CardType` bitflags and optional `CardIndex`.
pub fn compile_card(card: &CardData, index: Option<&CardIndex>) -> CardDocument {
    compile_card_text(&card.desc, Some(card.card_type), index)
}
