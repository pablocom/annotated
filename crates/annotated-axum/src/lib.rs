//! An [axum](https://docs.rs/axum) extractor, [`ValidJson`], that reads a JSON body with
//! [annotated](https://docs.rs/annotated)'s collecting deserialization, and answers its issues at once, up to 1,000 of
//! them.
//!
//! Every refusal is [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem details, as
//! `application/problem+json`: [`ProblemDetails`].
//!
//! - **Issues** are answered with 422, and the problem details list each issue's JSON Pointer, code, params and
//!   message, as its `detail`. That is the answer this crate recommends. An app that answers with a body of its own
//!   reads the issues from the [`ValidJsonRejection`] instead. annotated keeps at most 1,000 issues, so a body with
//!   more is answered with the first 1,000 and a top-level `detail` that says so: `there may be more issues than
//!   the 1000 listed`. [`Issues::is_complete`] says whether the issues are all of them.
//! - **A request it can't read** is answered with the status axum's own `Json` answers it with: 415 when it isn't
//!   sent as JSON, 413 when its body is larger than the app's limit, 400 when the body isn't JSON, and 422 when a
//!   value has the wrong type in a struct that doesn't collect type errors. The problem details' `detail` says what
//!   is wrong and where, and never repeats the value the client sent. A struct with
//!   `#[annotated(collect_type_errors)]` has its values of the wrong type answered as issues instead, at their JSON
//!   Pointers.
//!
//! ```
//! use annotated::Deserialize;
//! use annotated_axum::ValidJson;
//! use axum::Router;
//! use axum::http::StatusCode;
//! use axum::routing::post;
//!
//! #[derive(Deserialize)]
//! #[serde(rename_all = "camelCase")]
//! struct NewMember {
//!     #[validate(required, length(max = 50))]
//!     full_name: String,
//!     #[validate(range(min = 18, max = 120))]
//!     age: u8,
//! }
//!
//! async fn add_member(ValidJson(new_member): ValidJson<NewMember>) -> StatusCode {
//!     # let _ = (new_member.full_name, new_member.age);
//!     StatusCode::CREATED
//! }
//!
//! let app: Router = Router::new().route("/members", post(add_member));
//! ```
//!
//! # A response of your own
//!
//! [`ValidJsonRejection`] converts into the [`ProblemDetails`] it is answered with. To set their type, or any other
//! member, to your app's own, convert the rejection into a rejection of yours, and read the body through `ValidJson`
//! with axum's `FromRequest` derive:
//!
//! ```
//! use annotated_axum::{ProblemDetails, ValidJson, ValidJsonRejection};
//! use axum::extract::FromRequest;
//! use axum::response::{IntoResponse, Response};
//!
//! #[derive(FromRequest)]
//! #[from_request(via(ValidJson), rejection(InvalidBody))]
//! struct AppJson<T>(T);
//!
//! struct InvalidBody(ProblemDetails);
//!
//! impl From<ValidJsonRejection> for InvalidBody {
//!     fn from(rejection: ValidJsonRejection) -> Self {
//!         Self(ProblemDetails::from(rejection).with_type("https://example.com/problems/invalid-body"))
//!     }
//! }
//!
//! impl IntoResponse for InvalidBody {
//!     fn into_response(self) -> Response {
//!         self.0.into_response()
//!     }
//! }
//! ```
//!
//! To answer the issues in your app's own words, change them before they become problem details:
//! `ProblemDetails::from(issues.map(in_our_words))`. [`Issues::map`] returns them with each one as a function returns
//! it, and [`Issue::with_message`] gives an issue a message of yours.
//!
//! The rejection is an error too, so your rejection can log it: its `Display` says why the request was refused, and
//! its `source()` is the error it came from.
//!
//! It holds the issues as data, up to 1,000, and [`Issues::is_complete`] says whether the body may have more. To answer
//! them with a body of your own instead, match them in your rejection:
//!
//! ```
//! use annotated::{DeserializeError, Issues};
//! use annotated_axum::{ValidJson, ValidJsonRejection};
//! use axum::extract::FromRequest;
//! use axum::http::StatusCode;
//! use axum::response::{IntoResponse, Response};
//!
//! #[derive(FromRequest)]
//! #[from_request(via(ValidJson), rejection(ApiError))]
//! struct AppJson<T>(T);
//!
//! enum ApiError {
//!     Invalid(Issues),
//!     Unreadable(ValidJsonRejection),
//! }
//!
//! impl From<ValidJsonRejection> for ApiError {
//!     fn from(rejection: ValidJsonRejection) -> Self {
//!         match rejection {
//!             ValidJsonRejection::Deserialize(DeserializeError::Issues(issues)) => Self::Invalid(issues),
//!             rejection => Self::Unreadable(rejection),
//!         }
//!     }
//! }
//!
//! impl IntoResponse for ApiError {
//!     fn into_response(self) -> Response {
//!         match self {
//!             Self::Invalid(issues) => (StatusCode::BAD_REQUEST, issues.to_string()).into_response(),
//!             Self::Unreadable(rejection) => rejection.into_response(),
//!         }
//!     }
//! }
//! ```
//!
//! # Versions
//!
//! This crate works with axum 0.8. A new version of axum that breaks its API comes with a new version of this crate.

use std::borrow::Cow;
use std::error::Error;
use std::fmt::{self, Display};

use annotated::{DeserializeError, Issue, Issues, Problem};
use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, FailedToBufferBody, MissingJsonContentType};
use axum::extract::{FromRequest, OptionalFromRequest, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Serialize, Serializer};
use serde_json::Value;
use serde_json::error::Category;

/// A JSON body that could be read as a `T` and breaks none of its rules, read with [`annotated::json::from_slice`].
///
/// A request it doesn't read is refused with a [`ValidJsonRejection`], answered as [`ProblemDetails`].
///
/// `Option<ValidJson<T>>` takes a body only when the request has one: it is `None` for a request without a
/// `Content-Type`, as axum's `Option<Json<T>>` is, and refuses any other request `ValidJson` refuses.
///
/// ```
/// use annotated::Deserialize;
/// use annotated_axum::ValidJson;
/// use axum::Router;
/// use axum::routing::post;
///
/// #[derive(Deserialize)]
/// struct Filter {
///     #[validate(length(max = 50))]
///     name: String,
/// }
///
/// async fn search(filter: Option<ValidJson<Filter>>) -> String {
///     match filter {
///         Some(ValidJson(filter)) => format!("members named {}", filter.name),
///         None => "every member".to_owned(),
///     }
/// }
///
/// let app: Router = Router::new().route("/members/search", post(search));
/// ```
#[derive(Debug)]
pub struct ValidJson<T>(pub T);

impl<T, S> FromRequest<S> for ValidJson<T>
where
    T: for<'de> annotated::Deserialize<'de>,
    S: Send + Sync,
{
    type Rejection = ValidJsonRejection;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        if !has_json_content_type(request.headers()) {
            return Err(ValidJsonRejection::MissingJsonContentType(
                MissingJsonContentType::default(),
            ));
        }
        let body = Bytes::from_request(request, state)
            .await
            .map_err(ValidJsonRejection::BytesRejection)?;
        annotated::json::from_slice(&body)
            .map(Self)
            .map_err(ValidJsonRejection::Deserialize)
    }
}

impl<T, S> OptionalFromRequest<S> for ValidJson<T>
where
    T: for<'de> annotated::Deserialize<'de>,
    S: Send + Sync,
{
    type Rejection = ValidJsonRejection;

    async fn from_request(request: Request, state: &S) -> Result<Option<Self>, Self::Rejection> {
        if !request.headers().contains_key(header::CONTENT_TYPE) {
            return Ok(None);
        }
        <Self as FromRequest<S>>::from_request(request, state).await.map(Some)
    }
}

fn has_json_content_type(headers: &HeaderMap) -> bool {
    let Some(content_type) = headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Ok(media_type) = content_type.parse::<mime::Mime>() else {
        return false;
    };
    media_type.type_() == "application"
        && (media_type.subtype() == "json" || media_type.suffix().is_some_and(|suffix| suffix == "json"))
}

/// Why [`ValidJson`] didn't read a request.
///
/// As a response, it is the [`ProblemDetails`] it converts into. As an error, its `Display` says why the request was
/// refused, [`ValidJsonRejection::status`] says the status it is answered with, and its `source()` is the error it
/// came from: axum's rejection, `serde_json`'s error, or the [`Issues`].
///
/// New kinds may be added without a breaking change, so a `match` on it needs a wildcard arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum ValidJsonRejection {
    /// The request isn't sent as JSON: its `Content-Type` is neither `application/json` nor a type built on JSON,
    /// such as `application/vnd.api+json`. Answered with 415.
    MissingJsonContentType(MissingJsonContentType),
    /// The body couldn't be read: 413 when it is larger than the app's limit, and 400 when reading it failed.
    BytesRejection(BytesRejection),
    /// The body couldn't be read as a `T`. Its issues are [`DeserializeError::Issues`], answered with 422 and listed
    /// in the problem details: up to 1,000, and [`Issues::is_complete`] says whether the body may have more.
    /// `serde_json`'s own error is answered with 400 when the body isn't JSON, and with 422
    /// when a value has the wrong type in a struct that doesn't collect type errors, with a `detail` that says
    /// where, and never `serde_json`'s message, which repeats the value.
    Deserialize(DeserializeError<serde_json::Error>),
}

impl ValidJsonRejection {
    /// The status the rejection is answered with, the one axum's own `Json` answers the same request with: 415 when
    /// it isn't sent as JSON, 413 when its body is larger than the app's limit, 400 when the body can't be read or
    /// isn't JSON, and 422 for a value of the wrong type or for issues.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Self::MissingJsonContentType(rejection) => rejection.status(),
            Self::BytesRejection(rejection) => rejection.status(),
            Self::Deserialize(DeserializeError::Format(error)) if !error.is_data() => StatusCode::BAD_REQUEST,
            Self::Deserialize(_) => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }

    /// Why the request was refused, as its `Display` says it: `the body is not JSON: syntax error at line 1 column
    /// 2`. It is the `detail` of the problem details it is answered with, except for issues, which those list, and
    /// which it counts: `the body has 3 issues`, or `the body has 1000 issues, and may have more` when
    /// [`Issues::is_complete`] is `false`.
    #[must_use]
    pub fn body_text(&self) -> String {
        self.to_string()
    }
}

impl Display for ValidJsonRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingJsonContentType(_) => formatter
                .write_str("the request isn't sent as JSON: its Content-Type must be application/json or end in +json"),
            Self::BytesRejection(BytesRejection::FailedToBufferBody(FailedToBufferBody::LengthLimitError(_))) => {
                formatter.write_str("the body is larger than the server accepts")
            }
            Self::BytesRejection(_) => formatter.write_str("the body couldn't be read"),
            Self::Deserialize(DeserializeError::Format(error)) => write_what_is_wrong_with_the_json(error, formatter),
            Self::Deserialize(DeserializeError::Issues(issues)) => {
                write_how_many_issues_the_body_has(issues, formatter)
            }
            Self::Deserialize(_) => formatter.write_str("the body has issues"),
        }
    }
}

fn write_how_many_issues_the_body_has(issues: &Issues, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    let issues_listed = issues.as_slice().len();
    let noun = if issues_listed == 1 { "issue" } else { "issues" };
    write!(formatter, "the body has {issues_listed} {noun}")?;
    if !issues.is_complete() {
        formatter.write_str(", and may have more")?;
    }
    Ok(())
}

fn write_what_is_wrong_with_the_json(error: &serde_json::Error, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (line, column) = (error.line(), error.column());
    match error.classify() {
        Category::Data => write!(
            formatter,
            "a value at line {line} column {column} can't be read into the type expected"
        ),
        Category::Eof => write!(
            formatter,
            "the body is not JSON: unexpected end at line {line} column {column}"
        ),
        Category::Syntax | Category::Io => {
            write!(
                formatter,
                "the body is not JSON: syntax error at line {line} column {column}"
            )
        }
    }
}

impl Error for ValidJsonRejection {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::MissingJsonContentType(rejection) => Some(rejection),
            Self::BytesRejection(rejection) => Some(rejection),
            Self::Deserialize(DeserializeError::Format(error)) => Some(error),
            Self::Deserialize(DeserializeError::Issues(issues)) => Some(issues),
            Self::Deserialize(error) => Some(error),
        }
    }
}

impl IntoResponse for ValidJsonRejection {
    fn into_response(self) -> Response {
        ProblemDetails::from(self).into_response()
    }
}

/// A problem, as the response to send: [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem details, as
/// `application/problem+json`, with its status.
///
/// Its members are RFC 9457's:
///
/// - `type`: a URI that identifies the kind of problem. It is `about:blank` unless the app sets its own, and RFC 9457
///   says `about:blank` means no more than the status, so an app that documents its problems sets the URI of their
///   documentation with [`ProblemDetails::with_type`].
/// - `title`: a short summary of that kind of problem. It is the status's reason phrase unless the app sets its own,
///   and left out for a status that has none.
/// - `status`: the status it is answered with.
/// - `detail`, which explains this occurrence of the problem, and `instance`, a URI that identifies it, when they are
///   set. They are left out otherwise.
/// - Members of the app's own, which [`ProblemDetails::with_extension`] adds, as RFC 9457 lets a type of problem
///   have. They follow the others, in the order they were added.
///
/// The problem details of issues have the status 422, and an `errors` member that lists each issue, in the order
/// found, as RFC 9457's own example of validation errors does. annotated keeps at most 1,000 issues, so when
/// [`Issues::is_complete`] is `false` they have a `detail` too, `there may be more issues than the 1000 listed`,
/// which [`ProblemDetails::with_detail`] replaces. Each issue in `errors` has:
///
/// - `pointer`: where the issue is, as an [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901) JSON Pointer in its
///   string form, `/age`, rather than as the fragment of a URI, `#/age`. The value itself is `""`.
///   [`ProblemDetails::with_pointers_as_uri_fragments`] answers the fragments instead.
/// - `code` and `params`: the problem, as data, for a client that translates it or reacts to it.
/// - `detail`: the problem's English message, or the rule's own `message`.
///
/// ```json
/// {
///   "type": "about:blank",
///   "title": "Unprocessable Content",
///   "status": 422,
///   "errors": [
///     { "pointer": "/age", "code": "range", "params": { "min": 18, "max": 120 }, "detail": "must be between 18 and 120" }
///   ]
/// }
/// ```
///
/// It converts from a [`ValidJsonRejection`], into the problem details the rejection is answered with, and from
/// [`Issues`], so a handler that returns `Result<_, ProblemDetails>` answers the issues `Validate::validate` finds
/// with `?`. It converts from one [`Issue`] too, which an app makes for a check of its own, like an email that is
/// taken: the problem details list it alone, under the status 422. And it answers any other problem of the app's:
///
/// ```
/// use annotated_axum::ProblemDetails;
/// use axum::http::StatusCode;
///
/// async fn add_member() -> Result<StatusCode, ProblemDetails> {
///     Err(ProblemDetails::new(StatusCode::CONFLICT)
///         .with_type("https://example.com/problems/email-taken")
///         .with_detail("the email belongs to another member"))
/// }
/// ```
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct ProblemDetails(Box<Members>);

/// The members of [`ProblemDetails`], boxed so that a `Result<_, ProblemDetails>` stays as small as its success.
#[derive(Debug, Serialize)]
struct Members {
    r#type: Cow<'static, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Cow<'static, str>>,
    #[serde(serialize_with = "status_as_number")]
    status: StatusCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Cow<'static, str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<Cow<'static, str>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<IssueDetails>,
    #[serde(flatten)]
    extensions: Extensions,
}

/// The names of the members problem details have themselves: those RFC 9457 defines, and `errors`, which lists the
/// issues.
const OWN_MEMBERS: [&str; 6] = ["type", "title", "status", "detail", "instance", "errors"];

/// The members an app adds to its problem details, in the order it added them.
#[derive(Debug, Default)]
struct Extensions(Vec<(Cow<'static, str>, Value)>);

impl Extensions {
    fn set(&mut self, name: Cow<'static, str>, value: Value) {
        match self.0.iter_mut().find(|(added, _)| *added == name) {
            Some((_, current)) => *current = value,
            None => self.0.push((name, value)),
        }
    }
}

impl Serialize for Extensions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

#[derive(Debug, Serialize)]
struct IssueDetails {
    pointer: Pointer,
    #[serde(flatten)]
    problem: Problem,
    detail: String,
}

/// Where an issue is, as an RFC 6901 JSON Pointer in one of the two forms the RFC gives it.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Pointer {
    JsonString(String),
    UriFragment(String),
}

/// `pointer` as RFC 6901's section 6 writes it in the fragment of a URI: after a `#`, with each byte that
/// [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986#section-3.5) keeps out of a fragment percent-encoded.
fn uri_fragment_of(pointer: &str) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

    let mut fragment = String::with_capacity(pointer.len() + 1);
    fragment.push('#');
    for byte in pointer.bytes() {
        if may_be_in_a_uri_fragment(byte) {
            fragment.push(char::from(byte));
        } else {
            fragment.push('%');
            fragment.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
            fragment.push(char::from(HEX_DIGITS[usize::from(byte & 0x0F)]));
        }
    }
    fragment
}

fn may_be_in_a_uri_fragment(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?".contains(&byte)
}

impl ProblemDetails {
    /// A problem answered with `status`, of the type `about:blank`, whose title is the status's reason phrase.
    #[must_use]
    pub fn new(status: StatusCode) -> Self {
        Self::with_errors(status, Vec::new())
    }

    fn with_errors(status: StatusCode, errors: Vec<IssueDetails>) -> Self {
        Self(Box::new(Members {
            r#type: Cow::Borrowed("about:blank"),
            title: reason_phrase(status).map(Cow::Borrowed),
            status,
            detail: None,
            instance: None,
            errors,
            extensions: Extensions::default(),
        }))
    }

    /// The same problem, of the type `uri`: a URI that identifies the kind of problem, and should lead to its
    /// documentation.
    #[must_use]
    pub fn with_type(mut self, uri: impl Into<Cow<'static, str>>) -> Self {
        self.0.r#type = uri.into();
        self
    }

    /// The same problem, summed up as `title`, which should be the same for every problem of its type.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<Cow<'static, str>>) -> Self {
        self.0.title = Some(title.into());
        self
    }

    /// The same problem, with `detail`: what went wrong this time, for the client to correct it.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<Cow<'static, str>>) -> Self {
        self.0.detail = Some(detail.into());
        self
    }

    /// The same problem, with `uri` as its instance: a URI that identifies this occurrence of the problem.
    #[must_use]
    pub fn with_instance(mut self, uri: impl Into<Cow<'static, str>>) -> Self {
        self.0.instance = Some(uri.into());
        self
    }

    /// The same problem, with the extension member `name`: a member of the app's own beside those RFC 9457 defines,
    /// which its [section 3.2](https://www.rfc-editor.org/rfc/rfc9457#section-3.2) lets a type of problem have. A
    /// client that doesn't know the member ignores it.
    ///
    /// `value` is any JSON: a number, text, a list, or what `serde_json::json!` or `serde_json::to_value` make. The
    /// members an app adds follow the problem's own, in the order they were added, and one added again takes the
    /// new value in its place.
    ///
    /// A name the problem details already have a member under (`type`, `title`, `status`, `detail`, `instance` or
    /// `errors`) adds nothing, and the problem is returned unchanged: a JSON object with a name twice is read one way
    /// by one client and another way by the next.
    ///
    /// ```
    /// use annotated_axum::ProblemDetails;
    /// use axum::http::StatusCode;
    /// use serde_json::json;
    ///
    /// let out_of_credit = ProblemDetails::new(StatusCode::FORBIDDEN)
    ///     .with_type("https://example.com/probs/out-of-credit")
    ///     .with_title("You do not have enough credit.")
    ///     .with_extension("balance", 30)
    ///     .with_extension("accounts", json!(["/account/12345", "/account/67890"]));
    ///
    /// assert_eq!(
    ///     serde_json::to_value(&out_of_credit).unwrap(),
    ///     json!({
    ///         "type": "https://example.com/probs/out-of-credit",
    ///         "title": "You do not have enough credit.",
    ///         "status": 403,
    ///         "balance": 30,
    ///         "accounts": ["/account/12345", "/account/67890"]
    ///     })
    /// );
    /// ```
    #[must_use]
    pub fn with_extension(mut self, name: impl Into<Cow<'static, str>>, value: impl Into<Value>) -> Self {
        let name = name.into();
        if OWN_MEMBERS.contains(&name.as_ref()) {
            return self;
        }
        self.0.extensions.set(name, value.into());
        self
    }

    /// The same problem, with the `pointer` of each issue it lists as the fragment of a URI, `#/age`, rather than in
    /// its string form, `/age`. RFC 9457's example of validation errors writes its pointers so, and so do the
    /// clients written after it.
    ///
    /// The fragment is the one [RFC 6901's section 6](https://www.rfc-editor.org/rfc/rfc6901#section-6) defines: the
    /// pointer after a `#`, with each character a fragment can't hold percent-encoded as UTF-8, so a space is `%20`
    /// and a `%` is `%25`. A client percent-decodes it before it reads it as a JSON Pointer. The pointer of the
    /// value itself is `#`.
    ///
    /// ```
    /// use annotated::Validate;
    /// use annotated_axum::ProblemDetails;
    /// use serde_json::json;
    ///
    /// #[derive(Validate)]
    /// struct NewMember {
    ///     #[validate(range(min = 18))]
    ///     age: u8,
    /// }
    ///
    /// let issues = NewMember { age: 12 }.validate().unwrap_err();
    ///
    /// let problem = ProblemDetails::from(issues).with_pointers_as_uri_fragments();
    ///
    /// assert_eq!(
    ///     serde_json::to_value(&problem).unwrap()["errors"],
    ///     json!([{ "pointer": "#/age", "code": "range", "params": { "min": 18 }, "detail": "must be at least 18" }])
    /// );
    /// ```
    #[must_use]
    pub fn with_pointers_as_uri_fragments(mut self) -> Self {
        for issue in &mut self.0.errors {
            if let Pointer::JsonString(pointer) = &issue.pointer {
                issue.pointer = Pointer::UriFragment(uri_fragment_of(pointer));
            }
        }
        self
    }

    /// The status the problem is answered with.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.0.status
    }
}

/// The reason phrase of `status` as [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110#section-15) names it, which
/// renamed two that the `http` crate still calls by their old names.
fn reason_phrase(status: StatusCode) -> Option<&'static str> {
    match status {
        StatusCode::PAYLOAD_TOO_LARGE => Some("Content Too Large"),
        StatusCode::UNPROCESSABLE_ENTITY => Some("Unprocessable Content"),
        status => status.canonical_reason(),
    }
}

impl From<Issues> for ProblemDetails {
    fn from(issues: Issues) -> Self {
        let errors: Vec<IssueDetails> = issues.iter().map(IssueDetails::from).collect();
        let issues_listed = errors.len();
        let problem = Self::with_errors(StatusCode::UNPROCESSABLE_ENTITY, errors);
        if issues.is_complete() {
            return problem;
        }
        problem.with_detail(format!("there may be more issues than the {issues_listed} listed"))
    }
}

impl From<Issue> for ProblemDetails {
    fn from(issue: Issue) -> Self {
        Self::with_errors(StatusCode::UNPROCESSABLE_ENTITY, vec![IssueDetails::from(&issue)])
    }
}

impl From<ValidJsonRejection> for ProblemDetails {
    fn from(rejection: ValidJsonRejection) -> Self {
        match rejection {
            ValidJsonRejection::Deserialize(DeserializeError::Issues(issues)) => Self::from(issues),
            rejection => Self::new(rejection.status()).with_detail(rejection.to_string()),
        }
    }
}

impl From<&Issue> for IssueDetails {
    fn from(issue: &Issue) -> Self {
        Self {
            pointer: Pointer::JsonString(issue.path().json_pointer()),
            problem: issue.problem().clone(),
            detail: issue.message(),
        }
    }
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        let problem_json = [(header::CONTENT_TYPE, "application/problem+json")];
        (self.status(), problem_json, Json(self)).into_response()
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `serialize_with` passes the field by reference"
)]
fn status_as_number<S: Serializer>(status: &StatusCode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u16(status.as_u16())
}
