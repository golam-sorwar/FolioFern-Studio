//! Offline tabular import, reconciliation and reporting engine for Data Studio.
mod dates;
pub mod export;
pub mod import;
pub mod reconcile;
pub mod sources;
pub mod transform;

pub use export::{
    export_csv_exceptions, export_json, export_table_csv, export_table_xlsx, export_xlsx, safe_spreadsheet_text,
};
pub use import::import_bytes;
pub use reconcile::{pair_repeated_keys, reconcile, settle, Decimal, RowPair};
pub use sources::{
    from_found_table, import_clipboard_cells, import_html_tables, import_json, import_markdown_tables, import_xml,
};
pub use transform::{
    apply_transform, find_duplicate_groups, page_rows, preview_step, TransformHistory, TransformPreview,
};
