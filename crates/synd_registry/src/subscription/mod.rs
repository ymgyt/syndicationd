//! Subscription identities and current relation state.

pub mod decider;
mod handler;
mod projection;
pub mod query;
mod request;

pub use decider::SubscriptionReject;
pub use domain::subscription::{SubscribeOutcome, SubscriptionRequestId};
pub(crate) use handler::SubscriptionHandler;
pub(crate) use projection::SubscriptionProj;
pub(crate) use request::SubscriptionRequest;

impl From<&SubscriptionRequest> for SubscribeOutcome {
    fn from(request: &SubscriptionRequest) -> Self {
        Self::Requested {
            request_id: request.id,
            requested_at: request.requested_at,
        }
    }
}
