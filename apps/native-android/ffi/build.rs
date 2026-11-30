#[path = "../../../scripts/bundle_docs.rs"]
mod docs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    docs::bundle_docs("../../../docs/vault")
}
