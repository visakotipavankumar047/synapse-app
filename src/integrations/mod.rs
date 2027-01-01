#[allow(dead_code)]
pub mod adapter;
#[allow(dead_code)]
pub mod adapters;
#[allow(dead_code)]
pub mod canonical;
#[allow(dead_code)]
pub mod detect;
mod exports;
#[allow(dead_code)]
pub mod hash;
mod native;
#[allow(dead_code)]
pub mod pipeline;
#[allow(dead_code)]
pub mod registry;
pub mod sync;

#[allow(unused_imports)]
pub use adapter::{
    AdapterError, AdapterResult, DiscoveredSource, ImportRequest, IntegrationStatus,
    ProviderAdapter, ProviderCapabilities, SyncCursor,
};
#[allow(unused_imports)]
pub use canonical::{
    CanonicalAttachment, CanonicalConversation, CanonicalMessage, CanonicalTokenUsage,
    CanonicalToolCall, CanonicalToolResult,
};
#[allow(unused_imports)]
pub use detect::{detect_installed_tools, DetectedTool};
#[allow(unused_imports)]
pub use pipeline::{associate_imported_projects, run_import_bounded, DEFAULT_IMPORT_CONCURRENCY};
#[allow(unused_imports)]
pub use registry::{default_registry, ProviderRegistry};

#[cfg(test)]
mod tests;
