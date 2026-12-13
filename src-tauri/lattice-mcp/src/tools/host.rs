//! A call for something only a host's own windows can perform.

use std::{any::Any, fmt, sync::Arc};

/// A validated call for the host that added the tool to its [`Catalog`]: the
/// tool's `kind` says which of the host's own types the payload is, and the
/// host takes it back out with [`HostCall::payload`].
#[derive(Clone)]
pub struct HostCall {
    pub kind: &'static str,
    payload: Arc<dyn Payload>,
}

/// What a [`HostCall`] carries: anything a host can compare and print.
trait Payload: Any + fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn same(&self, other: &dyn Payload) -> bool;
}

impl<T: Any + fmt::Debug + PartialEq + Send + Sync> Payload for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn same(&self, other: &dyn Payload) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
}

impl HostCall {
    pub fn new<T: Any + fmt::Debug + PartialEq + Send + Sync>(
        kind: &'static str, payload: T,
    ) -> Self {
        Self { kind, payload: Arc::new(payload) }
    }

    /// The payload, when it is a `T`.
    pub fn payload<T: Any>(&self) -> Option<&T> {
        self.payload.as_any().downcast_ref()
    }
}

impl fmt::Debug for HostCall {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "HostCall({}: {:?})", self.kind, self.payload)
    }
}

impl PartialEq for HostCall {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.payload.same(&*other.payload)
    }
}
