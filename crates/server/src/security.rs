use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window,
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn from_env() -> Self {
        let max_requests = std::env::var("AUDITSENSE_RATE_LIMIT_MAX")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(15);
        let window_secs = std::env::var("AUDITSENSE_RATE_LIMIT_WINDOW_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(60);
        Self::new(max_requests, Duration::from_secs(window_secs))
    }

    pub fn check_key(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().map_err(|_| 1u64)?;
        let queue = buckets.entry(key.to_string()).or_default();

        while let Some(&front) = queue.front() {
            if now.duration_since(front) >= self.window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= self.max_requests {
            let retry_after = queue
                .front()
                .map(|oldest| {
                    let elapsed = now.duration_since(*oldest);
                    self.window
                        .saturating_sub(elapsed)
                        .as_secs()
                        .max(1)
                })
                .unwrap_or(1);
            return Err(retry_after);
        }

        queue.push_back(now);
        Ok(())
    }
}

fn fnv1a_hex(data: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub async fn rate_limit_middleware(
    State(limiter): State<RateLimiter>,
    req: Request,
    next: Next,
) -> Response {
    let key = if let Some(auth) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        format!("auth:{}", fnv1a_hex(auth.as_bytes()))
    } else if let Some(ip) = req
        .headers()
        .get("x-forwarded-for")
        .or_else(|| req.headers().get("x-real-ip"))
        .and_then(|v| v.to_str().ok())
    {
        format!("ip:{}", ip.split(',').next().unwrap_or("local").trim())
    } else {
        "local-client".to_string()
    };

    if let Err(retry_after) = limiter.check_key(&key) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(
                header::RETRY_AFTER,
                HeaderValue::from_str(&retry_after.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("60")),
            )],
            Json(serde_json::json!({
                "detail": format!("Rate limit exceeded. Maximum {} analysis/upload requests per {}s.", limiter.max_requests, limiter.window.as_secs())
            })),
        )
            .into_response();
    }

    next.run(req).await
}

pub fn allowed_origins_from_env() -> Vec<HeaderValue> {
    let mut origins = vec![
        HeaderValue::from_static("http://127.0.0.1:8080"),
        HeaderValue::from_static("http://localhost:8080"),
        HeaderValue::from_static("http://127.0.0.1:8000"),
        HeaderValue::from_static("http://localhost:8000"),
    ];

    if let Ok(extra) = std::env::var("AUDITSENSE_ALLOWED_ORIGINS") {
        for raw in extra.split(',') {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                if let Ok(hv) = HeaderValue::from_str(trimmed) {
                    if !origins.contains(&hv) {
                        origins.push(hv);
                    }
                }
            }
        }
    }

    origins
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_enforces_cap_within_window() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        assert!(limiter.check_key("user-1").is_ok());
        assert!(limiter.check_key("user-1").is_ok());
        assert!(limiter.check_key("user-1").is_ok());
        assert!(limiter.check_key("user-1").is_err());
        assert!(limiter.check_key("user-2").is_ok());
    }
}

