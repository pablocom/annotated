# Changelog

This file lists every change that users of annotated-axum can notice. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.1] - 2026-12-31

### Added

- `ProblemDetails::with_extension(name, value)` adds an extension member, which RFC 9457's section 3.2 lets a type of problem have: a member of the app's own, such as a `balance` or a `code`, whose value is any JSON. Extension members follow the problem's own, in the order they were added, and one added again takes the new value in its place. A name the problem details already have a member under (`type`, `title`, `status`, `detail`, `instance` or `errors`) adds nothing.
- `ProblemDetails::with_pointers_as_uri_fragments()` answers the `pointer` of each issue as the fragment of a URI, `#/age`, as RFC 9457's example of validation errors writes it, for an app whose clients read that form. It is the fragment RFC 6901's section 6 defines, so a character a fragment can't hold is percent-encoded as UTF-8: a space as `%20` and a `%` as `%25`. The string form, `/age`, is still the default.
- `ProblemDetails` converts from one `annotated::Issue`, which an app makes for a check of its own, like an email that is taken: 422, with `errors` listing that issue alone. Before, the app had to push the issue into a `Report` to answer it.

## [0.1.0] - 2026-11-28

### Added

- `ValidJson<T>`, an axum 0.8 extractor that reads a JSON body with `annotated::json::from_slice`. It answers every refusal with RFC 9457 problem details: the issues in a body with 422, and a request it can't read with the status axum's `Json` answers it with: 415, 413, 400, or 422 for a value of the wrong type in a struct that doesn't collect type errors. annotated keeps at most 1,000 issues, so a body with more is answered with the first 1,000 and a `detail` saying it may have more, when `Issues::is_complete` is `false`. The `detail` of a body it can't read says what is wrong and where, and never repeats the client's value. `Option<ValidJson<T>>` is `None` for a request without a `Content-Type`, as `Option<Json<T>>` is.
- `ValidJsonRejection`, which holds the issues as data, so an app can answer them with a response of its own. It is an error, as axum's rejections are: `Display` says why the request was refused, and how many issues the body has, `source()` is the error it came from, and `status()` and `body_text()` say how it is answered. It converts into the `ProblemDetails` it is answered with, for an app to set their type.
- `ProblemDetails`, RFC 9457 problem details as a response. It converts from `annotated::Issues`, whose `errors` member lists each issue's `pointer`, `code`, `params` and `detail`, as RFC 9457's example of validation errors does. `ProblemDetails::new(status)` answers any other problem, and `with_type`, `with_title`, `with_detail` and `with_instance` set its members to the app's own.

[Unreleased]: https://github.com/pablocom/annotated/compare/annotated-axum-v0.1.1...HEAD
[0.1.1]: https://github.com/pablocom/annotated/compare/annotated-axum-v0.1.0...annotated-axum-v0.1.1
[0.1.0]: https://github.com/pablocom/annotated/releases/tag/annotated-axum-v0.1.0
