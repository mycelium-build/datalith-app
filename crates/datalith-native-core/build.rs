//! Embeds the documentation vault (`docs/vault`): the core opens it read-only and copies it for
//! the parity walk (architecture §8.4, §12.7).

#[path = "../../scripts/bundle_docs.rs"]
mod docs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    docs::bundle_docs("../../docs/vault")
}
