use std::{collections::BTreeMap, sync::Arc};

use super::{adapter::ProviderAdapter, adapters::SupportedExportAdapter};

/// Extensible registry of AI provider adapters.
/// New adapters register here without rewriting core application code.
#[derive(Default)]
pub struct ProviderRegistry {
    adapters: BTreeMap<&'static str, Arc<dyn ProviderAdapter>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, adapter: Arc<dyn ProviderAdapter>) {
        self.adapters.insert(adapter.id(), adapter);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn ProviderAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn list(&self) -> Vec<Arc<dyn ProviderAdapter>> {
        self.adapters.values().cloned().collect()
    }
}

pub fn default_registry() -> ProviderRegistry {
    let mut registry = ProviderRegistry::new();
    for (id, name, provenance) in [
        ("chatgpt", "ChatGPT", "chatgpt-user-export-v1"),
        ("codex", "Codex", "codex-user-export-v1"),
        ("claude-code", "Claude Code", "claude-code-user-export-v1"),
        ("claude", "Claude", "claude-user-export-v1"),
        ("gemini", "Gemini", "gemini-user-export-v1"),
        ("cursor", "Cursor", "cursor-user-export-v1"),
    ] {
        registry.register(Arc::new(SupportedExportAdapter::new(id, name, provenance)));
    }
    registry
}
