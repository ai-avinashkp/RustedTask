//! Storage/analysis logic shared by the GPUI app, with zero GPUI dependency
//! so it stays unit-testable without a window. Direct port of the Tauri
//! build's `src-tauri/src/lib.rs` (storage) and `src/lib/analysis.ts`.

pub mod analysis;
pub mod model;
pub mod storage;
