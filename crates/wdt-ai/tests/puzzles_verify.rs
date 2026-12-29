// SPDX-License-Identifier: GPL-3.0-only

use wdt_ai::verify_puzzle_solvable;
use wdt_model::{GearCatalog, PuzzleCatalog, SpellCatalog};

#[test]
fn all_embedded_puzzles_have_a_verified_witness() {
    let puzzles = PuzzleCatalog::embedded();
    let spells = SpellCatalog::embedded();
    let gear = GearCatalog::embedded();
    assert!(!puzzles.puzzles.is_empty());
    for puzzle in &puzzles.puzzles {
        let solution = verify_puzzle_solvable(puzzle, &spells, &gear, 100_000);
        assert!(solution.solvable, "puzzle {} did not verify", puzzle.id);
        assert_eq!(solution.winning_line.len(), puzzle.solution_spell_ids.len());
    }
}
