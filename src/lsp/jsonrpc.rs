use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SERVER_NOT_INITIALIZED: i64 = -32002;
pub const UNKNOWN_ERROR_CODE: i64 = -32001;
pub const REQUEST_CANCELLED: i64 = -32800;
pub const CONTENT_MODIFIED: i64 = -32801;
pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Id {
    Number(i64),
    String(String),
}

#[derive(Debug)]
pub enum Message {
    Request {
        id: Id,
        method: String,
        params: Option<Value>,
    },
    Notification {
        method: String,
        params: Option<Value>,
    },
    Response {
        id: Id,
        result: Result<Option<Value>, ResponseError>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ResponseError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

pub fn parse_message(raw: &str) -> Result<Message, ResponseError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| ResponseError::new(PARSE_ERROR, e.to_string()))?;
    let obj = value
        .as_object()
        .ok_or_else(|| ResponseError::new(INVALID_REQUEST, "message is not an object"))?;
    let method = obj.get("method").and_then(Value::as_str);
    let id = obj.get("id");
    let params = obj.get("params").cloned();
    match (id, method) {
        (Some(id), Some(method)) => {
            let id = serde_json::from_value(id.clone())
                .map_err(|_| ResponseError::new(INVALID_REQUEST, "invalid id"))?;
            Ok(Message::Request {
                id,
                method: method.to_string(),
                params,
            })
        }
        (None, Some(method)) => Ok(Message::Notification {
            method: method.to_string(),
            params,
        }),
        (Some(id), None) => {
            let id = serde_json::from_value(id.clone())
                .map_err(|_| ResponseError::new(INVALID_REQUEST, "invalid id"))?;
            let result = match obj.get("error") {
                Some(err) => Err(serde_json::from_value(err.clone())
                    .map_err(|_| ResponseError::new(INVALID_REQUEST, "invalid error"))?),
                None => Ok(obj.get("result").cloned()),
            };
            Ok(Message::Response { id, result })
        }
        (None, None) => Err(ResponseError::new(INVALID_REQUEST, "missing method and id")),
    }
}

pub fn response(id: &Id, result: Result<Option<Value>, ResponseError>) -> Value {
    let mut obj = serde_json::json!({"jsonrpc": "2.0", "id": id});
    match result {
        Ok(value) => {
            obj.as_object_mut()
                .unwrap()
                .insert("result".to_string(), value.unwrap_or(Value::Null));
        }
        Err(err) => {
            obj.as_object_mut()
                .unwrap()
                .insert("error".to_string(), serde_json::to_value(err).unwrap());
        }
    }
    obj
}
