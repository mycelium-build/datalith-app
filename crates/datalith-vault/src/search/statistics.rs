//! Corpus statistics for persistent document-provider indexes. Tantivy includes
//! tombstones in BM25 statistics and estimates token totals when merging them.
use std::collections::HashMap;
use std::sync::Mutex;

use tantivy::index::SegmentId;
use tantivy::query::Bm25StatisticsProvider;
use tantivy::schema::{Field, IndexRecordOption, Value};
use tantivy::tokenizer::TokenStream;
use tantivy::{DocSet, Opstamp, Searcher, TantivyDocument, Term};

type SegmentField = (SegmentId, Option<Opstamp>, Field);

#[derive(Default)]
pub(super) struct TokenCounts(Mutex<HashMap<SegmentField, u64>>);

pub(super) struct LiveStatistics<'a> {
    pub searcher: &'a Searcher,
    pub counts: &'a TokenCounts,
}

impl Bm25StatisticsProvider for LiveStatistics<'_> {
    fn total_num_docs(&self) -> tantivy::Result<u64> {
        Ok(self.searcher.num_docs())
    }

    fn total_num_tokens(&self, field: Field) -> tantivy::Result<u64> {
        let segments = self.searcher.generation().segments();
        let mut cache = self
            .counts
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache.retain(|(id, stamp, _), _| segments.get(id) == Some(stamp));
        let mut total = 0u64;
        for segment in self.searcher.segment_readers() {
            let key = (segment.segment_id(), segment.delete_opstamp(), field);
            if let Some(count) = cache.get(&key) {
                total = total.saturating_add(*count);
                continue;
            }
            let mut analyzer = self.searcher.index().tokenizer_for_field(field)?;
            let store = segment.get_store_reader(1)?;
            let mut count = 0u64;
            for doc in store.iter::<TantivyDocument>(segment.alive_bitset()) {
                let doc = doc?;
                for value in doc.get_all(field).filter_map(|v| v.as_str()) {
                    analyzer
                        .token_stream(value)
                        .process(&mut |_| count = count.saturating_add(1));
                }
            }
            cache.insert(key, count);
            total = total.saturating_add(count);
        }
        drop(cache);
        Ok(total)
    }

    fn doc_freq(&self, term: &Term) -> tantivy::Result<u64> {
        let mut count = 0u64;
        for segment in self.searcher.segment_readers() {
            let index = segment.inverted_index(term.field())?;
            let n = if let Some(alive) = segment.alive_bitset() {
                index
                    .read_postings(term, IndexRecordOption::Basic)?
                    .map_or(0, |mut postings| postings.count(alive))
            } else {
                index.doc_freq(term)?
            };
            count = count.saturating_add(u64::from(n));
        }
        Ok(count)
    }
}
