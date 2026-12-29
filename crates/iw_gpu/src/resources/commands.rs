//! Native frame command ownership. The producer supplies the explicit order
//! in which encoders and pre-finished buffers must reach the queue.
use std::sync::mpsc::{Receiver, sync_channel};
use wgpu::{CommandBuffer, CommandEncoder, Queue, SubmissionIndex};

enum Pending {
    Encoder(CommandEncoder),
    Finishing(Receiver<CommandBuffer>),
}

#[derive(Default)]
pub struct CommandBatch {
    pending: Vec<Pending>,
}

impl CommandBatch {
    pub fn push_encoder(&mut self, encoder: CommandEncoder) {
        self.pending.push(Pending::Encoder(encoder));
    }

    /// Finish on the frame workers while the caller records the next encoder.
    pub fn finish_encoder(&mut self, encoder: CommandEncoder) {
        let (done, finished) = sync_channel(1);
        frame::workers::compute_pool().spawn(move || {
            let _ = done.send(encoder.finish());
        });
        self.pending.push(Pending::Finishing(finished));
    }

    pub fn append(&mut self, other: &mut Self) {
        self.pending.append(&mut other.pending);
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Finish in append order, retaining the vector's capacity for later
    /// frames. Encoders finishing on a worker keep their place in the order.
    pub fn drain(&mut self) -> impl Iterator<Item = CommandBuffer> + '_ {
        self.pending.drain(..).map(|pending| match pending {
            Pending::Encoder(encoder) => encoder.finish(),
            Pending::Finishing(finished) => finished.recv().expect("command encoder worker"),
        })
    }

    pub fn submit(&mut self, queue: &Queue) -> Option<SubmissionIndex> {
        if self.is_empty() {
            return None;
        }
        Some(queue.submit(self.drain()))
    }
}
