pub mod node;
pub mod storage;
mod tests;

use super::{
    distance::DistanceFn,
    labels::LabeledVector,
    stats::{StatsDistanceComparison, StatsNodeRead},
    storage::{NodeDistanceMeasure, Storage},
};
use node::{PlainNode, ReadablePlainNode};
use storage::PlainStorage;

use crate::access_method::node::ReadableNode;
use crate::util::IndexPointer;

pub enum PlainDistanceMeasure {
    Full(LabeledVector),
}

impl PlainDistanceMeasure {
    pub fn calculate_distance<S: StatsDistanceComparison>(
        distance_fn: DistanceFn,
        query: &[f32],
        vector: &[f32],
        stats: &mut S,
    ) -> f32 {
        assert!(!vector.is_empty());
        assert!(vector.len() == query.len());
        stats.record_full_distance_comparison();
        (distance_fn)(query, vector)
    }
}

/* This is only applicable to plain, so keep here not in storage_common */
pub struct IndexFullDistanceMeasure<'a> {
    // We store an OWNED copy of the reference node's full vector rather than the
    // ReadablePlainNode itself. Holding the ReadablePlainNode would keep a buffer
    // share-lock live across `get_distance`, which reads another node that may
    // land on the same buffer/block. On PostgreSQL 19 the buffer manager aborts
    // the backend if a buffer it already share-locks is share-locked again, so we
    // release the lock up-front by copying the vector out. The compared vectors
    // are identical to before, so this is behavior-preserving.
    vector: Vec<f32>,
    storage: &'a PlainStorage<'a>,
}

impl<'a> IndexFullDistanceMeasure<'a> {
    /// # Safety
    ///
    /// The caller must ensure that:
    /// 1. The index_pointer is valid and points to a properly initialized PlainNode
    /// 2. The storage reference remains valid for the lifetime 'a
    /// 3. The node at index_pointer is not modified while this IndexFullDistanceMeasure exists
    pub unsafe fn with_index_pointer<T: StatsNodeRead>(
        storage: &'a PlainStorage<'a>,
        index_pointer: IndexPointer,
        stats: &mut T,
    ) -> Self {
        let rn = unsafe { PlainNode::read(storage.index, index_pointer, stats) };
        // Copy the vector out and drop the node (releasing its share lock) before
        // this measure is used to read other nodes.
        let vector = rn.get_archived_node().vector.as_slice().to_vec();
        Self { vector, storage }
    }

    /// # Safety
    ///
    /// The caller must ensure that:
    /// 1. The readable_node is valid and points to a properly initialized PlainNode
    /// 2. The storage reference remains valid for the lifetime 'a
    /// 3. The node at readable_node is not modified while this IndexFullDistanceMeasure exists
    pub unsafe fn with_readable_node(
        storage: &'a PlainStorage<'a>,
        readable_node: ReadablePlainNode<'a>,
    ) -> Self {
        // Copy the vector out; `readable_node` (and its share lock) is dropped when
        // this function returns.
        let vector = readable_node.get_archived_node().vector.as_slice().to_vec();
        Self { vector, storage }
    }
}

impl NodeDistanceMeasure for IndexFullDistanceMeasure<'_> {
    unsafe fn get_distance<T: StatsNodeRead + StatsDistanceComparison>(
        &self,
        index_pointer: IndexPointer,
        stats: &mut T,
    ) -> f32 {
        let rn1 = PlainNode::read(self.storage.index, index_pointer, stats);
        let node1 = rn1.get_archived_node();
        let vec2 = self.vector.as_slice();
        assert!(!node1.vector.is_empty());
        assert!(node1.vector.len() == vec2.len());
        let vec1 = node1.vector.as_slice();
        (self.storage.get_distance_function())(vec1, vec2)
    }
}
