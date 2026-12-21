# Architecture

The [README](README.md) shows how to use `annotated`. This document is for working on it: the principles the library keeps, the terms it uses, and how the code is built and why. Read it before changing the crates.

## Principles

- **Every problem at once.** A client fixing a request sees everything that is wrong with it in one response, instead of one field per round trip.
- **serde decides the names.** A field is reported under the name serde reads it by, whatever `rename_all`, `rename` or `alias` it has. That name is worked out by the same code serde's derive uses, so the crate never has a naming scheme of its own.
- **The format is the user's.** The library works with any serde format. It reports a path as a list of segments (field, index, key), and the user chooses how to render it: as a JSON Pointer, a dotted path or anything else.
- **Problems are data.** Each problem has a stable code and parameters, for code that translates it or reacts to it, and an English message for people. A rule can replace that message with its own `message`.
- **Nothing to pay on the success path.** Validating a valid value allocates nothing. A path is built only when something fails, rules are plain functions the compiler inlines, and each regular expression is compiled once.
- **Open for the user's rules.** Built-in rules are ordinary functions, and a user's own rules work the same way: on a field with `custom(...)`, or on the whole struct.
- **Rules are pure.** A rule looks at the value and nothing else. A check that needs I/O, like "is this email already taken", belongs in the application, after validation.

## Terms

Use these words, with these meanings, in code, docs and conversation.

- **Rule:** a check a value must pass, written in `#[validate(...)]`: `required`, `length(max = 50)`, `email`.
- **Issue:** one thing wrong with a value, and the path where it was found. It is a broken rule, a missing field or a value of the wrong type.
- **Problem:** the kind of issue: a stable code, its parameters and an English message.
- **Path:** where in the value an issue was found: a field, an element's index, a map's key, or the value itself.
- **Issues:** the issues found in one validation, at most the limit of its report. This is the error type, and it is never empty.
- **Report:** the issues found so far, while a value is being checked. It can be empty, and it keeps at most its limit: 1,000 by default, and only its first issue when it fails fast. At the end it becomes `Issues`, or `Ok(())` when it is empty.
- **Nested value:** a field's value whose type has rules of its own: it implements `Validate`, or annotated's `Deserialize`. `nested` checks it with the field's rules, `each(nested)` checks each element so, and `not_nested` leaves its rules unchecked on purpose. A field holding one needs one of the three.
- **Validation:** checking a value that already exists against its rules, with `Validate::validate`.
- **Collecting deserialization:** deserializing through `annotated::Deserialize`. It reports missing fields and broken rules together, and values of the wrong type too when the struct opts in.

## The two ways in

1. **Validation** checks a value that already exists. `#[derive(Validate)]` implements `Validate`, and `value.validate()` returns `Ok(())` or the issues found, up to 1,000. It works on any struct or enum, whether or not serde built it.
2. **Collecting deserialization** builds a value and validates it in one go. `#[derive(Deserialize)]` generates a serde visitor for the struct or enum. The visitor passes its location down into nested values, so a missing field at any depth becomes an issue instead of stopping serde. It runs the same rules as validation and reports every problem together. The derive also implements `serde::Deserialize`, so the type still works anywhere serde does.

Both report a field under the name serde reads it by. To find that name, the derives read `#[serde(...)]` attributes with `serde_derive_internals`, which publishes the code serde's own derive reads them with.

- `#[derive(Deserialize)]` reads the input as serde would, so an attribute `serde_derive_internals` refuses is a compile error, with its message.
- `#[derive(Validate)]` needs the names only, and serde's own derive, when the type has it, reports an attribute it refuses. So `Validate` leaves such an attribute out, one added by a later serde say, and reads the others: since `serde_derive_internals` stops reading a `#[serde(...)]` at its first error, they are read again one by one then. A type whose attributes all read pays nothing for it.

## Issues, problems and paths

```text
Issues ──1..*── Issue ──── Path ──0..*── PathSegment (Field | Index | Key)
                  │
                  ├──── Problem (#[non_exhaustive] enum, with code() and params())
                  └──── message override (Option<Cow<'static, str>>)
```

**`Issues`** is the error type.

- It is never empty.
- It implements `std::error::Error` and `Display`, which prints one issue per line.
- Iterating over it yields each `Issue` in the order it was found: fields in declaration order, then struct-level rules.

A **`Issue`** has a `Path`, a `Problem` and an optional message override. `message()` returns the override when there is one, with its `{param}` placeholders filled from the problem's parameters. Otherwise it returns the problem's English message.

An app can build issues too, to join one it already has to a report: one found by another validation, or by a check of its own, like "this email is taken". `Issue::new(path, problem)` makes one, `with_message` gives it a message of its own, and `Report::push_issue` records it as it is, within the report's limit like any push. `Issues` is still made only by a report, so it stays never empty and says truly whether it is complete.

An app can change the issues it was given, to say them its own way before it answers them: in other words, in another language, or at the path they have in a larger document. `Issues::map` returns them with each one as a function returns it. It keeps how many they are, their order and whether they are complete, so what the report said of them still holds.

A built-in problem is made by its rule, through `Rule::problem`, so it holds what the rule's own issue would: `Rule::<str>::problem(&rules::length().max(50))`. There are no constructors for the data variants, since the rule already says what each holds. Every built-in rule answers its problem, but a `length` or a `range` without bounds. `InvalidType` and `UnknownVariant` are made only by collecting deserialization.

**`Problem`** is `#[non_exhaustive]`, so adding a built-in problem is not a breaking change. The `Bounds` a length or a range problem holds are too, so neither is adding a kind of bounds.

- Every variant has a stable snake_case `code()`. For a problem reported by a built-in rule, the code is the rule's name: the `ipv4` rule reports the code `ipv4`.
- Every variant has named `params()`, for code that translates messages or reacts to a problem.
- A parameter is a `ParamValue`: an integer, a float or text. Because parameters are typed, a translator can pick a plural form or compare a bound without parsing text. An integer is stored as an `i128`, so every primitive integer fits exactly, except a `u128` too large for an `i128`, which is kept as text.
- In a message, a `{param}` placeholder is replaced by the parameter as `Display` prints it.
- Your own rules report with `Problem::custom(code, message)`. `.with_param(name, value)` adds a parameter, which is a number or text. The message's `{param}` placeholders are filled from those parameters when it is displayed, in the same place and the same way as an override's.

A **`Path`** is a list of segments.

- A segment is a field (`&'static str`, the serde name), an element's index, or a map's key (rendered with `Display`).
- A key is at most `PathSegment::MAX_KEY_CHARS`, 256 `char`s. A longer key is cut to its first 256 `char`s followed by `…`, so an issue under a key from the input holds a bounded copy of it however long the key is. The key is rendered through a `fmt::Write` that stops it there, so a long key is never rendered whole. `Path::key` cuts a key the same way, and `Location` compares a key with a path's key as cut, so a path built by hand equals the path of an issue under the same key.
- `Display` prints a path in dotted form: `members[1].name`. A map's key goes in brackets, like an index: `labels[en]`.
- A map's key comes from the input, so `Display` escapes in it `\` and every char that could break a line or hide text, as `str::escape_debug` does: control chars, line and paragraph separators, bidirectional overrides and zero-width chars. It leaves quotes and other printable chars as they are. So a key can't forge another line of `Issues`, or of the message of the serde error that carries them. A `PathSegment`'s own `Display` escapes a key the same way.
- `json_pointer()` returns it as an RFC 6901 JSON Pointer: `/members/1/name`. There a key is data, so it is kept as it is, but for `~` and `/`, written `~0` and `~1`.
- The root path has no segments. An issue a struct-level rule finds on the validated struct itself has the root path.

**Serialized**, with the `serde` feature, the issues are data an app can send as they are. The shape follows zod's issues and pydantic's `loc`, so a client that knows either reads it:

```json
[{ "path": ["members", 1, "name"], "code": "length", "params": { "max": 50, "unit": "chars" }, "message": "must be at most 50 characters long" }]
```

- `Issues` is the sequence of its issues. Whether they are complete isn't in it: an app sends that apart if its clients need it.
- An `Issue` is a struct of four fields: `path`, `code`, `params` and `message`, which is what `Issue::message()` returns.
- A `Path` is the sequence of its segments, `[]` for the root. A `PathSegment` is its bare value: a field or a key as a string, kept as it is, and an index as a number. A path a client reads as data needs no escaping and no pointer syntax.
- A `Problem` on its own is a struct of `code` and `params`. `params` is a map in the problem's own order, there and empty when it has none.
- A `ParamValue` is its bare value. An integer is written as an `i64` when one holds it, else as a `u64` or an `i128`, since many formats can't write an `i128`. A float is an `f64`, and text a string.
- The impls are written by hand, so the crate needs serde's `derive` feature for none of them. annotated-axum's problem details use them for each issue's `code` and `params`.

## Nothing to pay on the success path

- `Validate::validate_into(&self, at: &Location<'_>, found: &mut Report)` does the work. `validate()` is a provided method that calls it at the root.
- A `Location` is a linked list on the stack: it is `Root`, or a parent location plus one segment. So descending into a field or an element allocates nothing. A `Location` is turned into an owned `Path` only when an issue is recorded.
- `Report` allocates when it records its first issue, not before.
- A rule is a small value built inline where it is used: `rules::length().max(50)`. Its constructor and builder methods are `const fn` wherever they can be, so the compiler folds them away. A check is a call to `Rule::check(&rule, value) -> Result<(), Problem>`, and a `Problem` is built only when the check fails.
- `pattern` is the one rule with expensive setup. The derive generates a `static` `LazyLock<Regex>` for each regular expression, which every rule matching it within the derive shares, the check and the rules as data alike, so each expression is compiled once. Two derives on one type have one each: an item can't be shared between them. The derive also builds the expression at compile time, with the same `regex` crate and the same limits, so one that doesn't parse, or is too big to compile, is a compile error, and the `LazyLock` can't fail at run time.

Claims about speed are backed by the [benchmarks](benchmarks/README.md), a workspace of their own beside the crates. They compare validation and collecting deserialization against `validator`, `garde`, `serde_valid` and `wary`.

## Rules

A rule is a type that implements `annotated::Rule<T>` for every `T` it can check:

```rust
pub trait Rule<T: ?Sized> {
    fn check(&self, value: &T) -> Result<(), Problem>;
}
```

It can also say what it requires, as data, through `Rule::problem`. [Rules in a JSON Schema](#rules-in-a-json-schema) is built on that.

Built-in rules are generic over small capability traits, not over concrete types:

- `length` checks anything that has a length: `str`, `String`, `Cow<str>`, `Vec`, slices, sets, maps.
- `email` and `url` check anything that is `AsRef<str>`.
- `range` checks anything that is `PartialOrd` and `Display`.

So the rules work unchanged on `Box<str>`, `Arc<str>` or your own string type.

`range` needs no capability trait of its own. When a value is out of range, it reports its bounds as numbers if the checked type is a primitive number type, and as text rendered with `Display` for any other type. The two cases are told apart at run time, and only once a value is out of range.

### How `#[validate(...)]` turns into code

Each entry in `#[validate(...)]` is one rule. The derive turns the entry into a call to the rule's constructor, then checks the field with the rule it returns:

| Written | Becomes |
|---|---|
| `email` | `::annotated::rules::email()` |
| `length(min = 1, max = 50)` | `::annotated::rules::length().min(1).max(50)` |
| `pattern = r"^\d{5}$"` or `pattern(r"^\d{5}$")` | `::annotated::rules::pattern(&GENERATED_STATIC_REGEX)` |
| `contains = "@"` or `contains("@")` | `::annotated::rules::contains("@")` |
| `custom(not_reserved)` | `::annotated::rules::custom(not_reserved)` |
| `my_rules::nif` | `my_rules::nif()` |
| `my_rules::iban(country = "ES")` | `my_rules::iban().country("ES")` |

- A single name is a built-in rule, looked up in `annotated::rules`. A path is your own rule, looked up at that path and written with the same syntax. So a team's rules module reads exactly like the built-ins.
- The table writes annotated as `::annotated`. The generated code names it by the path `#[annotated(crate = "...")]` gives, when there is one, as [The generated code](#the-generated-code) says.
- `name = value` and `name(value)` pass one value to the constructor. `name(key = value, …)` calls the builder method `key` for each pair. Mixing the two forms in one rule is a compile error.
- `message = "…"` is reserved in every rule's arguments. The derive takes it out and attaches it to the issue, so the rule never sees it.
- A rule takes each named argument once, `message` included, since a builder method called twice would leave only its last value. A built-in `length` or `range` whose `min` is greater than its `max`, and a `length` with `equal` beside `min` or `max`, are compile errors too: they would refuse every value. The derive can compare bounds only when both are written as literals, numbers with or without a sign. Others, such as constants, are left to the rule, and a rule of your own is left alone.
- `custom(f)` takes any `Fn(&T) -> Result<(), Problem>`.

### Rules the derive handles itself

- **`required`** means the value is present: a string is not empty and not only whitespace, and a collection is not empty. It is an ordinary rule over the `Required` capability trait. On an `Option` field, it checks the `Option` itself and not the value inside, and it means that the field's key is in the input, with `null` accepted:
  - Collecting deserialization reports an absent key as `Problem::Missing`, the problem of any other absent field, so absence has one code whatever the field's type. It does so even when serde would give the field a default, and the issue carries the rule's `message`.
  - A value that already exists can't say whether its key was there, so every `Option` passes the rule itself, `None` included. `validate()` checks nothing for it, and neither does `each(required)` on optional elements, which are always present.
  - Only a field read by its key has one to ask for. A skipped field, a flattened one and a tuple variant's element pass, as does an `Option` behind a type alias the derive can't see, whose absent key is `missing` already.
- **Other rules on an `Option` field** check the value inside, and are skipped when the field is `None`. The derive recognizes an `Option` field by how its type is written: a path ending in `Option<T>`, in parentheses or not, and as a `macro_rules!` passes it as `$t:ty`.
- **`nested`** validates a field whose type implements `Validate`. The field's segment is added to the location, so issues inside it are reported at their full path.
  - The crate implements `Validate` for `Box<T>`, `Rc<T>`, `Arc<T>`, `&T`, `&mut T` and `Cow<'_, T>`, which check the value they point to at their own location and answer its `rules()`, and for tuples of up to 16 elements, which check each element at its index. So a nested value can be behind a pointer, and the elements of a tuple are reported as a list's are: `leg[1].street`.
  - It isn't implemented for collections: their elements are checked with `each(nested)`, which goes through `HasElements`. That keeps a single way to reach elements, and `each` can hold other rules beside `nested`.
- **`not_nested`** says that the rules of the field's type are left unchecked on purpose. It is no rule: it checks nothing, describes nothing in `rules()`, and takes no arguments. It goes on the field, not inside `each`, and beside `nested` it is a compile error. `Validate` doesn't check the value's rules, and `Deserialize` reads the value as serde does, so a type deriving annotated's `Deserialize` still ends deserialization with its issues as one error.
- **`each(...)`** applies its rules to every element of a collection, reported at the element's index, or to every value of a map, reported at its key. `each(nested)` validates every element as a struct.
  - It works on anything that implements the `HasElements` capability trait: `Vec`, `VecDeque`, arrays, slices, `HashSet`, `BTreeSet`, `HashMap` and `BTreeMap`, and any of these behind a reference or a `Box`, like `&'a [T]` or `Box<[T]>`.
  - A set's element is at its index in the set's iteration order, which for a `HashSet` is arbitrary. `Deserialize` checks the elements of a set it reads in the order of the input instead, as [Sets](#sets) says.
  - Elements that are `Option`s are treated like `Option` fields. To find the element type, the derive again goes by how the collection's type is written, looking through `&` and `Box`. A map's values are its second type argument, whatever comes after it (`HashMap<K, V, S>`). Any other collection's elements are its first type argument. A type counts as a map when its name ends in `Map`.
- **Struct-level `#[validate(custom(f))]`** takes an `Fn(&Self) -> Result<(), Problem>` and reports at the struct's own location. `custom(f, field = repeated_password)` reports at that field instead, under its serde name. It accepts `message` like any rule. On the struct, `#[validate(...)]` accepts only `custom(...)` rules and `report_all`, in one attribute or in several. Any other rule there is a compile error.

### A nested value needs `nested`

A field holding a [nested value](#terms) without `nested` would compile and go wrong without a word: `Validate` would never check the value's rules, and `Deserialize` would have serde read the value through the serde `Deserialize` generated for its type, so its issues would end deserialization as one error, at paths inside the value, and the struct's own issues would be lost. So such a field is a compile error, unless `not_nested` says to leave its rules unchecked.

- **Asking in a constant.** A derive sees tokens, and can't ask whether a type implements a trait. The code it generates can: for each field with neither `nested` nor `not_nested`, a `const` asserts that no type it asks about has rules of its own. `annotated::__private::OwnRules<T>` has an inherent associated constant for each question, `EXIST_FOR_VALIDATE` where `T: Validate` and `EXIST_FOR_DESERIALIZE` where `T: Deserialize<'static>`, and the trait `NoOwnRules` gives every `OwnRules<T>` the same constants, `false`. An inherent item is found before a trait's, but only where its bounds hold, so the constant is `true` exactly for a type with rules of its own. This is the `impls` crate's technique.
- **Which question.** `Validate` asks whether a type implements `Validate`. `Deserialize` asks whether it implements annotated's `Deserialize` for a field serde reads, and whether it implements `Validate` for a field it doesn't, one skipped or read by a function, whose `nested` rule checks it with `Validate`. A skipped variant is never read, and `Deserialize` asks nothing of its fields.
- **Which types.** The field's type, and each type written in it: a path's generic arguments, the elements of a tuple, an array or a slice, and what a reference points to, through groups and parentheses. So `Address`, `Option<Address>`, `Vec<Address>`, `Box<Address>`, `(Address, u8)` and `HashMap<String, Vec<Address>>` are each refused, with one error for the field, whichever type inside it has rules.
- **What is left alone.** A type that mentions a type, const or lifetime parameter of the item, after `Self` is replaced by the type's name, since a constant can't name them: the derive can't tell, and asks nothing about it, though it still asks about the types written inside it that mention none. A `PhantomData<T>` holds no value, so neither it nor its `T` is asked about. A trait object, a function pointer, a raw pointer, `impl Trait` and a macro in type position are not looked into.
- **What isn't asked, to save compile time.** A type named as a primitive or `String`, which has no rules, and one named `Option`, `Box`, `Rc`, `Arc`, `Cow`, `Vec`, `VecDeque`, `HashMap`, `BTreeMap`, `HashSet` or `BTreeSet`, which has rules only through the types it holds, which are asked about. A field with nothing left to ask about gets no constant, so a struct of plain fields compiles as before. A type of the user's named like one of these isn't asked about either, and is left as it was before.
- **Where the error points.** The constant is generated at the field's type, so the error is there, and there is one for each field, so a build reports every field that needs `nested`. Its message says which of `nested` and `each(nested)` fits, from how the type is written: `nested` for a type without type arguments, alone, in an `Option` or behind a `Box`, an `Rc`, an `Arc` or a reference, `each(nested)` for a collection `each` goes through, a list, an array, a slice, a set or a map, whose elements are such a type, and both otherwise. A struct deriving both traits gives two errors for one such field.

### The generated code

The derives generate code into the user's module, among the user's names, so it relies on none of them:

- **Its locals are hygienic**, so a field named `value` or `found` is never one of them. Every path it names is absolute, primitive types included, so a user's `Option`, `Result` or `str` in scope changes nothing, and so does `#![no_implicit_prelude]`.
- **Its items are not.** An item's name resolves where the code is, so the items and parameters the code declares beside the user's tokens, `__Visitor`, `__Field`, `__D`, `'de`, `_annotated` and the others in `reserved_names.rs`, would take the place of the user's of the same name. As serde's derive refuses a lifetime named `'de`, each derive refuses the names it gives its own, wherever the user's tokens could name them: the type's name, its generics, a field's type and the attributes. A field or a variant can have any name.
- **`Self` is the type deriving**, in a field's type, a bound or a rule's arguments. As serde's derive does, the derive replaces it with the type's name before generating code, since the code that reads a field runs in a visitor of its own, where `Self` would be the visitor.
- **Code at a place in the user's code**, such as a field's type, is there so that an error in it points at that place. It keeps the derive's own hygiene all the same, through `quote_at!`, so an item passed through a `macro_rules!` derives like any other, and lints take the code for generated code. `clippy.toml` disallows `quote_spanned!`, which would give the code the hygiene of the user's tokens.
- **Its crates are named by one path each.** The code names annotated `_annotated` and serde `_serde`, and the anonymous `const` it sits in binds them, in `generated.rs`: annotated to `::annotated`, or to the path `#[annotated(crate = "path")]` gives, so that a crate re-exporting annotated can offer the derives, and serde to annotated's re-export, or to the path `#[serde(crate = "path")]` gives. Both derives read `#[annotated(...)]` on the struct or the enum, and refuse it on a variant or a field.
- **Lints leave it alone.** Every impl is `#[automatically_derived]`, and code at a place in the user's code keeps the derive's hygiene, so lints take it for generated code. As serde's derive does, the code allows the use of a deprecated item when the type or one of its variants is deprecated, since it has to name them. The hostile shapes deny clippy's pedantic and nursery groups, the restriction lints crates commonly deny, and rustc's allowed-by-default lints, so a lint that finds something in the generated code fails CI's clippy run.
- **`crates/annotated/tests/hostile_shapes.rs`** derives both traits on shapes meant to break a macro, with every warning denied. A shape the derives break belongs there first.

## Semantics, settled

### Every field is checked, and each stops at its first failure

Every field is checked. Within one field, rules run in the order written, and the first one that fails stops the rest of that field's rules. So a blank value isn't also reported as too short, and a cheap rule can guard an expensive one.

- An issue found inside the field by `nested` or `each` counts as a failure of the field too.
- With `#[validate(report_all)]` on the struct, every failing rule is reported instead.
- Under `each`, every element is checked, whatever happened to the others.

### Struct-level rules come last

They run after every field, in the order written.

- A rule with `field = name` counts as that field's last rule. It is skipped when the field has already failed, and once one of them fails for a field, the later ones for the same field are skipped. So a blank repeated password is reported as required, and not also as different from the password. With `report_all` on the struct, none of them is skipped.
- A rule without `field` runs whether or not any field failed.
- The generated code keeps whether a field named by a struct-level rule passed in a local `bool`, so this costs nothing on the success path.

### Failing fast is chosen per call

`value.validate_fail_fast()`, `annotated::from_deserializer_fail_fast`, and `annotated::json::from_str_fail_fast` and `from_slice_fail_fast` stop at the first issue of any kind and return exactly that one.

- It is always the issue the full report would list first, so the two modes agree on it.
- The same struct is checked either way, and nested values follow the mode of the call.
- `Report::failing_fast()` starts a fail-fast report, one [limited](#a-report-keeps-at-most-its-limit) to a single issue, and `is_finished()` returns whether it already has that issue. Generated code calls `is_finished()` only right after recording an issue, so the success path pays nothing for it. When the report is finished, the generated code stops. If it was checking an element, it also tells `HasElements` to skip the remaining elements.
- During validation, when a nested value finishes the report, its parent doesn't stop at once, because checking for that after every nested value would slow down the valid path. The parent records nothing more, and stops at its own next issue or at its end. Under `each(nested)`, the remaining elements are still checked, and the parent stops when that `each` ends.
- During deserialization, the parent does stop at once. It appends the nested value's buffered issues itself, and calls `is_finished()` right after.
- Deserializing still reads the input to its end, because a field is known to be missing only then. Nested values are checked while they are read, into a buffer that fails fast too, so their rules run whatever was found before them. The checking pass that follows is what stops at the first issue.

### A report keeps at most its limit

A value read from input can have as many issues as the input makes it. A list of `{}` against a struct with four required fields is four issues for every three bytes: a 2 MiB body was 2.8 million issues and 704 MiB held, where serde stops at the first error. So a report keeps at most its limit, and holds no more however long the input is.

- `Report::new()` keeps `Report::DEFAULT_LIMIT`, 1,000. `failing_fast()` is a limit of 1, `limited_to(n)` a limit of `n`, and `unlimited()` of `usize::MAX`. A limit of 0 is taken as 1, so that no limit lets a value with issues pass.
- Every entry point that starts a report has a `_limited_to` twin that takes the limit. serde's own `Deserialize`, which the derive implements through `from_deserializer`, keeps the default.
- `is_finished()` returns whether the report holds as many issues as its limit. What failing fast skips once the report is finished, any limit skips too. The input is still read to its end, and nothing more is kept.
- `new_alike()` keeps the limit, so the buffer of a part of a value holds at most as many as the report it joins. `append` takes only as many as the limit has room for, the first ones.
- `Issues::is_complete()` is `false` when the report reached its limit, so the value may have more issues than are listed. That includes every fail-fast report with its issue.

The promise: a report never keeps more than its limit, and the issues it keeps are listed in the order the full report, one without a limit, lists them. For structs, enums and lists, they are its first ones, since their issues are found in that order. Maps are the exception.

**Maps.** A map reports its values' issues in its own order, so it holds each value's issues apart until it has read every entry, as [the `Deserialize` trait](#the-deserialize-trait) says. Each value is read into a report of its own, whose limit is what the map's report has room for, less the issues the map already holds, and 1 once that is none.

- So a map holds at most that room, plus one issue for each value read after the room ran out. Its values' issues can't multiply the limit.
- Every value keeps at least its first issue, so failing fast stays exact: the value the map lists first still has the issue the full report lists first.
- A value given again for its key replaces the earlier one, and the issues of the earlier one no longer count.
- A map whose report is already finished keeps none of its values' issues.
- Past the limit, which issues are kept is unspecified: the map joins its values' issues in its order, and a value it lists early may have kept only its first, because the map read it after the room ran out. The values after it still join theirs, so the report fills up to its limit.

**Keeping no more.** A part of a value whose report reached its limit may have more issues than it kept. When a report takes every issue of such a part and still has room, an issue found later would be listed before those left out. So the report lowers its limit to what it holds: it is finished, and its issues aren't complete.

- `append` does this after taking the issues of a finished report. A map does it once it has joined every value's issues, if one of their reports was finished.
- So does a list checked element by element under `each(...)`. When an element's `nested` rule doesn't run, because a rule before it broke, its buffered issues are dropped. If the elements' buffer had reached its limit, those of the elements after it may have been left out. So once none of the buffer's issues is waiting, the report keeps no more.
- A report can then stop below its limit, and what it keeps is still the first issues of the full report.

### Strings are never trimmed

Rules check the value exactly as the code that receives it will see it. Only `required` gives whitespace a meaning: it treats a string of only whitespace as empty.

### `length` counts `char`s on strings by default

A `char` is a Unicode scalar value.

- `unit = "bytes"` counts UTF-8 bytes.
- `unit = "graphemes"`, behind the `unicode` feature, counts what a person sees as one character.
- On a collection, `length` counts elements, and writing `unit` is a compile error. A unit turns `length()` into a `StringLength` rule, which checks only strings.

### Field names come from serde

With no `#[serde(...)]` attributes, a field's name is its name in the struct, without `r#`.

The field of a struct with `#[serde(transparent)]` has no name: serde reads the struct as that field, so `Validate` reports the field's issues at the struct's own location, as for a flattened field. A skipped field beside it keeps its name. `#[derive(Deserialize)]` refuses `transparent`, for now.

### A URL is RFC 3986's, with RFC 3987's characters

`url` accepts an absolute URI with an authority, as [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) defines it in section 3 and appendix A:

```text
scheme "://" authority path-abempty [ "?" query ] [ "#" fragment ]
```

- **International characters.** [RFC 3987](https://www.rfc-editor.org/rfc/rfc3987) section 2.2 extends that grammar with `ucschar` in the host, path, query and fragment, and `iprivate` in the query. So `https://bücher.de/straße` passes.
- **Scheme.** It is compared with the accepted schemes ignoring ASCII case.
- **Host and port.** The host is `[IPv6address]`, an IPv4 address or an `ireg-name`. The port is `*DIGIT`.
- **Percent-encoding.** A `%` must be followed by two hexadecimal digits.
- **Everything else breaks the rule:** whitespace, including before or after the URL, a backslash or a control character.

The rule departs from that grammar where it accepts what no one means by a URL, or refuses URLs in everyday use:

- **The host can't be empty**, as [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) section 4.2.1 requires of `http`.
- **No userinfo.** Section 4.2.4 deprecates it for `http` and `https`, and it is rejected for every scheme, so the rule keeps a single definition.
- **The port is at most 65535.** It can still be empty.
- **No `IPvFuture`** host, such as `[v1.x]`. No scheme the rule is meant for has one.
- **A host that ends in a number is an IPv4 address**, four decimal numbers from 0 to 255 without leading zeros. A browser reads `2130706433`, `127.1` or `0x7f.0.0.1` as `127.0.0.1`, which the grammar calls a registered name. A host ends in a number as the [URL Standard](https://url.spec.whatwg.org/#ends-in-a-number-checker) says: its last label, after one trailing dot is set aside, is all digits, or `0x` followed by hexadecimal digits. So `192.0.2.16.` is an IPv4 address, and `256.0.0.1..` a registered name.
- **The host has no percent-encoding**, which a browser decodes before reading the host: `%31%32%37.0.0.1` is `127.0.0.1` to it.
- **No whitespace or invisible character**, even those RFC 3987's `ucschar` takes: Unicode's `White_Space` and `Default_Ignorable_Code_Point` break the rule anywhere. They make a URL look like another one.
- **A query and a fragment also take `[`, `]` and `|`**, which browsers send as they are: `?filter[x]=1`, `?family=A|B`.

The recognizer is written by hand, as small functions named after the grammar's productions, and allocates nothing.

## Collecting deserialization

### The `Deserialize` trait

```rust
pub trait Deserialize<'de>: Sized {
    fn deserialize_at<D: serde::Deserializer<'de>>(
        deserializer: D,
        at: &Location<'_>,
        found: &mut Report,
    ) -> Result<Option<Self>, D::Error>;
}
```

It mirrors `Validate::validate_into`: the value is read at the location `at`, and every issue in it is pushed into `found`. It returns one of three things:

| Returned | Meaning |
|---|---|
| `Ok(Some(value))` | The value could be built. Rules in it may still have been broken, and those issues are in `found`. |
| `Ok(None)` | The value couldn't be built, because a field inside it is missing or has the wrong type. `found` says why. |
| `Err(error)` | The format's own error: a syntax error, an unknown field under `deny_unknown_fields`, a duplicate field, or a type error when type errors aren't collected. It ends deserialization, as it would with serde. |

A value whose fields were all present is returned as `Some` even when `found` is already finished from failing fast. The parent needs the value: it may check it with other rules before its `nested` rule, and an issue from one of those comes first in the full report. Returning the value is what lets failing fast return that same first issue.

The trait shares its name with serde's trait, the way serde's own derive and trait share one. `#[derive(annotated::Deserialize)]` implements it.

The crate implements the trait for the containers a `nested` or `each(nested)` field can hold, whenever their elements implement it: `Option<T>`, `Box<T>`, `Rc<T>`, `Arc<T>`, `Vec<T>`, `VecDeque<T>`, `Box<[T]>`, arrays `[T; N]`, tuples of up to 16 elements, `HashMap<K, V, S>` and `BTreeMap<K, V>`.

- An element of a sequence, an array or a tuple is read at its index, and a value of a map at its key (`K: serde::Deserialize + Display`). Both are read through a `DeserializeSeed` that carries the location.
- Each accepts what serde's own implementation accepts and fails as it fails, with the same `expecting`: a sequence's size hint reserves no more than serde's cap, and an array or a tuple given too few elements is serde's `invalid_length` error. Differential tests read the same bodies through both. `Rc<T>` and `Arc<T>` are built from the `T` read, as `Box<T>` is, so they don't need serde's `rc` feature. An array is read in place, as serde reads one, so it allocates nothing of its own, and it is implemented for every `N`, where serde stops at 32.
- The implementations compose, so `Option<Vec<Address>>` works with no code of its own.
- A container is built only when everything in it could be built.
- A map keeps each value's issues apart until it has read every entry. It then reports them in the order it iterates over its values, which is the order `Validate` checks them in. It holds no more than [its limit](#a-report-keeps-at-most-its-limit) allows.
- When a key appears twice, the later value replaces the earlier one, and its issues replace the earlier ones too. serde keeps the last value in the same way.
- A `HashMap`'s iteration order is known only once the map is built. To report in that order, it clones the key of a value that was built but has issues, which is why it needs `K: Clone`.
- A set has no implementation. A field holding one is read as the list of its elements, as [Sets](#sets) says.

### What `#[derive(Deserialize)]` generates

**A serde visitor for the struct.** It has a field identifier that matches the serde names and aliases (read with `serde_derive_internals`, as the `Validate` derive reads them), `visit_map` and `visit_seq`, and one slot per field.

- A field without `nested` is read with serde's `Deserialize`: its type has no rules of its own, or `not_nested` says to read it so.
- A field with `nested`, or with `each(...)` holding `nested` at any depth, is read through `annotated::Deserialize`, with a `DeserializeSeed` at `at.field(name)`. Its issues go into a `Report` of the field's own, where they wait until the field's turn in declaration order. The buffer allocates only if something inside the field fails.

**A checking pass after the last field is read.** The pass goes through the fields in declaration order. It runs inside the visitor, where the slots are, so the struct is built straight from them.

- A field that was absent from the input is `Problem::Missing` (code `missing`) at its name. An absent `Option` field is `None` instead, as with serde, unless `required` asks for its key.
- A field that was present runs its rules exactly as `Validate` does. The same expansion code generates them, reading the slot instead of `self`.
- At a field's `nested` rule, the field's buffered issues are appended to `found`, and they count as a failure of the field.
- When a nested field's value couldn't be built, its buffered issues are reported and its other rules are skipped, since they need the value.
- At the end, if every field could be built, the struct is built and its struct-level rules run, as in `Validate`. Otherwise they are skipped, and `deserialize_at` returns `None`.

**Elements under `each(...)`.** The issues of a collection's elements wait in the field's buffer, in the order `HasElements` goes through the elements. The crate's containers report them in that same order. A set is read as a list, whose order is the input's, and its elements are checked before the field's checks, as [Sets](#sets) says.

- When the `each` holds nothing but `nested`, the whole buffer is appended to `found` at the `each` rule, as `nested` on the field would do. The buffer holds exactly the elements' issues, already in order.
- Otherwise the pass goes through the elements as `Validate` does, running every rule inside `each(...)` on each one. At an element's `nested` rule, it moves the issues at the front of the buffer that belong to that element's location into `found`. When an element's `nested` rule didn't run, because an earlier rule on that element failed, the element's buffered issues are dropped. If the buffer had reached its limit, `found` then [keeps no more](#a-report-keeps-at-most-its-limit) once the buffer is empty.
- If a collection reported issues in any other order, they are appended after its elements, so none is lost.
- A field's rules can name `nested` only once, because the field's value is read only once.

**Failing fast, and the limit.** A nested field's buffer has the limit of `found`, so when failing fast it holds only the first issue of that value's full report. The pass checks `found.is_finished()` after recording an issue or appending a buffer, and stops as soon as it is true, whatever the limit. If all the fields were present, the struct is still built, but its struct-level rules don't run.

**The same report as serde followed by `validate()`.** For input that has every field with the right type, collecting deserialization reports exactly what deserializing with serde and then calling `validate()` would report, in the same order. Tests pin that equivalence. The elements of a set are the one exception: they are checked in the order of the input, as [Sets](#sets) says.

**An implementation of `serde::Deserialize`.** It calls `annotated::from_deserializer` and turns `Issues` into `D::Error::custom`, with the issues in the message, up to the default limit of 1,000. So plain `serde_json::from_str::<T>` still validates, and so does a struct that holds this one as an ordinary serde field.

**Attributes.** The derive reads:

- `#[validate(...)]`, like the `Validate` derive.
- `#[annotated(...)]`, for its own options.
- The `#[serde(...)]` attributes in [Serde attributes](#serde-attributes).
- Serde attributes that only change serializing, which it accepts and ignores, since deserializing never uses them: `skip_serializing`, `skip_serializing_if`, `serialize_with`, `getter`, `into`, `bound(serialize = ...)`, and the serializing half of `rename`, `rename_all` and `bound`.

Any other serde attribute on the struct or the enum is a compile error that names the accepted ones, until each is supported deliberately. A field and a variant take every attribute serde has for them.

**Generics.** Type and const parameters are supported, with bounds, defaults and where clauses, and lifetime parameters for borrowing, as [Borrowing](#borrowing) says. The bounds are decided as serde's derive decides them, by `bounds.rs`: each type parameter a field uses is bounded by the trait the field is read through. A field type that can't be read is then an error at the field.

- A field read by serde bounds the type parameters it uses by serde's `Deserialize<'de>`.
- A field with nested values bounds the type parameters of their type by `annotated::Deserialize<'de>`, and the rest of its type's by serde's, since annotated's containers read their keys with serde. The nested values' type is found the way `each` finds an element's type, by how the field's type is written: a `HashMap<K, V>` with `each(nested)` bounds `V` by annotated's trait and `K` by serde's.
- A field whose default is `Default::default()` bounds the type parameters it uses by `Default`, and a nested value checked with `Validate`, as [Serde attributes](#serde-attributes) says, those of its type by `Validate`.
- A type parameter used only in `PhantomData` is bounded by nothing. Neither is one used only in the type deriving, under a trait the derive implements: in a recursive `children: Vec<Tree<T>>`, `T` needs what reading a `Tree<T>` needs, which the impl being written already says. Bounding `T` by `annotated::Deserialize` there would refuse a `Tree<u8>`.
- Like serde's, these bounds can ask more than a type needs: a `Wrapper<T>` with `nested` bounds `T` by annotated's trait, whatever `Wrapper<T>` needs. `#[serde(bound = "...")]`, or `#[serde(bound(deserialize = "..."))]`, gives the bounds instead, as with serde: on the struct or the enum, every bound, and on a field or a variant, those of what it reads, but for `Default`, which serde infers even then. The bounds given apply to every impl the derive writes, the types reading a field through a function included.

The `Validate` derive bounds the type parameters of each nested value by `Validate` the same way.

### Serde attributes

The derive reads a field the way serde's derive reads it with the same attributes. It reads these:

| On | Attributes |
|---|---|
| The struct | `rename_all`, `rename`, `deny_unknown_fields`, `expecting`, `default`, `bound` |
| A field | `rename`, `alias`, `default`, `skip_deserializing`, `skip`, `deserialize_with`, `with`, `borrow`, `flatten`, `bound` |

**Rules check every value the struct ends up with.** A value from `default`, a skipped field's value, and a value read by `deserialize_with` are checked by the field's rules like any other. So the report stays the one serde followed by `validate()` gives, but for the absent key of an `Option` that `required` asks for, which serde reads as its default or `None`.

- annotated doesn't read such a value itself, so it can't check a `nested` rule while reading it. It checks the value with `Validate::validate_into` at the field's location instead, after the last key. The field's type must implement `Validate`, and when it doesn't, the compile error points at the field's type.

#### `default`

- On a field, `#[serde(default)]` gives an absent field `Default::default()`, and `#[serde(default = "path")]` gives it `path()`. The field is never `Problem::Missing`, unless it is an `Option` with `required`, which asks for its key whatever the default.
- On the struct, `#[serde(default)]` gives each absent field its value in `Self::default()`, and `#[serde(default = "path")]` its value in `path()`. A field's own `default` comes first.
- annotated makes a default only when a field is absent, so a complete input pays nothing for it.
- Only an absent field takes its default. An `Option` field given as `null` is `None`, as with serde.
- A struct read from a sequence gives a missing element at the end its default the same way.

#### `skip_deserializing` and `skip`

- The field is never read. Its value is its own `default`, else the struct's `default`, else `Default::default()`.
- Its name isn't one of the struct's field names. A key with that name is an unknown key: ignored, or an error under `deny_unknown_fields`, as with serde.

#### `deserialize_with` and `with`

- The field is read by `path(deserializer)`, or by `module::deserialize(deserializer)` for `with = "module"`. Its rules check the value the function returns.
- Without `collect_type_errors`, the function's error ends deserialization, as with serde.
- As with serde, the field is `Problem::Missing` when it is absent, even an `Option`, unless it has a default: only the function knows what an absent value would be. The function reads the field's key like any other, so `required` on an `Option` asks for that key here too, default or not.
- With `collect_type_errors`, the field is read into `Content` first, and the function reads it from there:
  - When the function fails because a value has the wrong type, is out of range or has the wrong length, through serde's `invalid_type`, `invalid_value` or `invalid_length`, the failure is a `Problem::InvalidType` at the field, as for any other field. None of these quote the input.
  - Any other error, such as one the function makes with `Error::custom`, ends deserialization as the format's error. Its message may repeat the input, so it never becomes an issue.
- As in serde's derive, the function reads its field through a type of its own, whose `Deserialize` calls the function, since the function is generic over the deserializer. A field read by a function is bounded by no trait: the function says what it needs, in bounds on the struct or in `#[serde(bound = "...")]`.

#### Borrowing

- A struct can have lifetime parameters. As with serde, a `&str` or `&[u8]` field borrows from the input, and any other field borrows with `#[serde(borrow)]`, or with `#[serde(borrow = "'a + 'b")]` for some of its lifetimes.
- The impl requires `'de` to outlive each borrowed lifetime, worked out the way serde's derive works it out. When one of them is `'static`, serde's derive implements `Deserialize<'static>` instead. annotated writes `'de: 'static`, which allows the same inputs, so the generated code keeps one shape.
- For a `Cow<str>` or `Cow<[u8]>` field with `borrow`, `serde_derive_internals` names a reading function in serde's private module. The derive calls annotated's own copy instead, in `annotated::__private`.
- When the input can't lend a value, for example a JSON string with an escape in it, a borrowed field fails as with serde: the format's error, or `Problem::InvalidType` under `collect_type_errors`. `Content` keeps lent strings and bytes borrowed, so borrowing works the same with the option.

#### `flatten`

- A flattened field's keys sit in the struct's own map, as with serde. The struct keeps every key that isn't one of its fields in a buffer, `Leftovers`, and reads each flattened field from the buffer after the last key, in declaration order, through annotated's own `FlatMapDeserializer`. serde's is private to serde.
  - A flattened struct takes the keys it knows, and a flattened enum the first key that names one of its variants. An enum collecting type errors buffers that entry alone, so the other keys stay for the flattened fields after it, and no key naming a variant is the format's error, as with serde.
  - A flattened map reads every key still in the buffer without taking it, as serde's does, so the flattened fields after it still find theirs. It reads a copy of each entry, which allocates for every value the format didn't lend.
  - As in serde, the buffered values are read as human-readable.
- A flattened field has the struct's own location. Issues inside a flattened `Address` are at `street`, not at `address.street`, because that is where they are in the input. The `Validate` derive agrees: `nested` on a flattened field validates it at the struct's location.
  - A rule on the flattened value as a whole, such as `length` on a flattened map, reports at the struct's location. A rule under `each` reports at each key.
  - A flattened field's issues come at its place among the fields.
- A flattened `Option<T>` is `None` when `T` can't be built from the buffer, as with serde, and the issues found trying are dropped. The derive recognizes the `Option` by how its type is written, like every `Option` it handles. A flattened `Option` hidden behind a type alias is read as `Some` of its value. It has no key of its own, so `required` on it checks nothing: a flattened `T` reports what is missing inside it.
- With `collect_type_errors` on the struct, a flattened field without `nested` whose buffered keys don't fit its type is a `Problem::InvalidType` at the struct's location. A `nested` flattened field follows its own type's option.
- As in serde, a struct with a flattened field is read with `deserialize_map`, so it can't be read from a sequence.
- `flatten` together with `deny_unknown_fields` on the same struct is a compile error: a key meant for a flattened field can't be told from an unknown one while the struct reads its own keys.
- Buffering allocates: a `Content` for each key that isn't one of the struct's fields. Only a struct with a flattened field buffers. Every other struct reads as before.

**No serde dependency for the user.** The generated code reaches serde through `annotated::__private::serde`, so a crate using the derive depends on `annotated` alone. As with serde's derive, `#[serde(crate = "path")]` names another path to serde.

### Enums

Both derives work on enums, with every kind of variant: unit, newtype, tuple and struct.

- A variant's fields take `#[validate(...)]` rules as a struct's fields do. A newtype or tuple variant takes them on its unnamed fields: `Card(#[validate(nested)] CardDetails)`.
- On the enum, `#[validate(...)]` takes `custom(f)` rules and `report_all`, as on a struct. A rule gets `&Self` and reports at the enum's location, after the variant's fields. `custom(f, field = name)` is a compile error on an enum, since a field belongs to one variant: such a rule goes on that variant.
- On a variant with fields, `#[validate(...)]` takes `custom(f)` rules, for a rule across the variant's fields. A rule gets `&Self`, the enum, since a variant's fields are not a type of their own. It is checked only when the value is that variant, after the variant's fields and before the enum's rules.
  - It reports where the variant's content is in the input: `card` when externally tagged, the enum's own location with `tag` or `untagged`, and `data` with `tag` and `content`.
  - `custom(f, field = name)` reports at that field of the variant instead, and counts as the field's last rule, as [on a struct](#struct-level-rules-come-last). A tuple variant's element is named by its index: `field = 1`. A newtype variant's value is where the variant's content is, so a rule naming it with `field = 0` reports there too, and is skipped once the value has failed a rule of its own.
  - A unit variant takes no rules, since it has no fields to check. Its rule goes on the enum.
  - A struct in a newtype variant, `Card(#[validate(nested)] CardDetails)`, can check the same thing with a struct-level rule, which gets the struct.

**Paths follow the input.** An issue inside a variant is reported where its value is in the input, as serde lays the variant out. The `Validate` derive reads the same serde attributes, so validating reports the same paths as deserializing.

| Representation | Input | An issue at `number` in the variant `card` |
|---|---|---|
| External, the default | `{"card": {"number": …}}` | `card.number` |
| Internal, `tag = "type"` | `{"type": "card", "number": …}` | `number` |
| Adjacent, `tag = "type", content = "data"` | `{"type": "card", "data": {"number": …}}` | `data.number` |
| Untagged | `{"number": …}` | `number` |

- A newtype variant's value is at the variant's location: `card`, when externally tagged.
- A tuple variant's elements are at their index: `point[1]`.
- A variant with `#[serde(untagged)]` in a tagged enum is at the enum's location, as in an untagged enum.

**Reading each representation.** The derive reads each one as serde's derive does, and buffers only what serde buffers.

- **External.** The enum is read through `deserialize_enum`, with nothing buffered. A variant name the enum doesn't know is the format's error, since a streaming parser can't skip a value whose shape it doesn't know. With `collect_type_errors` on the enum, the enum is read into `Content` first, unless a type around it buffered it already, or it is flattened, where it is the entry naming its variant. So an unknown variant is a `Problem::UnknownVariant` at the enum's location, and a value that isn't the enum at all is a `Problem::InvalidType` there. In a format with a syntax of its own for enums, such an enum can't be buffered, and stays the format's error, as [Values of the wrong type](#values-of-the-wrong-type) says.
- **Internal.** Every key but the tag is buffered, as serde does. A missing tag is `Problem::Missing` at the tag's name, and a tag that names no variant is `Problem::UnknownVariant` there. The variant is then read from the buffer.
- **Adjacent.** As with serde, the content is read straight from the input when the tag comes first, and buffered when the tag comes after it. A missing tag is `Problem::Missing` at the tag's name, and a missing content is `Problem::Missing` at the content's name, unless the variant needs none, as with serde. A sequence needs its content whatever the variant, as serde reads one. A tag that names no variant is `Problem::UnknownVariant` at the tag's name, and its content is skipped.
- **The tag** is read as serde reads it, by what reads the enum: an internal tag, and an adjacent tag at the head of a sequence, as a name, and an adjacent tag in a map as a unit variant, a name or a map of a name to `null`. A name is a string, or a variant's index where the reader takes one: MessagePack does, JSON doesn't, and serde's buffer takes an index written as a `u8` or a `u64`. A string from a format is read as the name it is, straight away. A format can't go on past a value it refused, so a tag of any other type is buffered first, and annotated's buffer reads it as the format would, as [Values of the wrong type](#values-of-the-wrong-type) says: a tag that names no variant is an issue, whatever its type. A tag in annotated's buffer is read where it is.
- **Untagged.** The value is buffered, as serde does, and the variants are tried in order. The value is the first variant that can be built: every field in it is present and has the right type.
  - Broken rules don't stop a variant from being built. They are reported, so the report stays the one serde followed by `validate()` gives.
  - The issues found trying the variants that couldn't be built are dropped.
  - When no variant can be built, the issue is a `Problem::InvalidType` at the enum's location. `expected` is the enum's `expecting`, or else `untagged enum Name`, and `found` is the kind of value.
- **Untagged variants in a tagged enum.** As with serde, the whole value is buffered, and the tagged variants are tried first, then the untagged ones in order. When none can be built, the issue is the one an untagged enum reports.

**A value that fits no variant is an issue.** In an internally tagged, adjacently tagged or untagged enum, a tag that names no variant, or a value no variant fits, is reported as an issue, with or without `collect_type_errors`, and reading goes on. The value is buffered, or its content can be skipped, so nothing stops the parser. Type errors inside the variant that was chosen follow the enum's `collect_type_errors`, as a struct's fields do.

**`Problem::UnknownVariant`** has the code `unknown_variant` and one parameter, `expected`: the names the enum accepts, aliases included, as serde lists them, comma-separated: `card, transfer`. Its message is `must be one of {expected}`. It never repeats the name that was sent. Under `collect_type_errors`, a field holding a plain serde enum reports it too, at the field, instead of `invalid_type`: annotated's error type implements serde's `unknown_variant`, which hands it the names the enum accepts.

**Serde attributes.** The derive reads everything serde reads on an enum:

| On | Attributes |
|---|---|
| The enum | `tag`, `content`, `untagged`, `rename_all`, `rename_all_fields`, `rename`, `deny_unknown_fields`, `expecting`, `bound` |
| A variant | `rename`, `alias`, `rename_all`, `skip_deserializing`, `skip`, `other`, `untagged`, `deserialize_with`, `with`, `borrow`, `bound` |
| A variant's field | Everything a struct's field takes, in [Serde attributes](#serde-attributes) |

- A skipped variant can't be read: its name is unknown, as with serde.
- A unit variant with `other` is read for any tag that names no other variant, as with serde, so the enum reports `Problem::UnknownVariant` only for a tag that is no name at all, such as `true`, or an integer in JSON.
- A variant with `deserialize_with` is read by the function. Its fields' rules check what the function returns, and its nested values are checked with `Validate`, as for a field read by a function.
- `deny_unknown_fields` applies to the keys of struct variants, and to the keys of an adjacently tagged enum other than its tag and content, as with serde.

**How it's generated.** The enum gets an identifier for its variant names and a visitor that reads the variant through serde's `EnumAccess`. Each struct, tuple or newtype variant is then read by the same code a struct gets for its fields, in a block of its own, building the variant instead of a struct. Its visitor is given the location where the variant's content is. A newtype variant's value is read whole, through a seed, and a struct variant with a flattened field as a map, as serde's derive reads them. As in serde's derive, a struct variant takes its fields from a sequence too when it is read by its name or beside its tag, but from a map alone when it is untagged or the content of an adjacently tagged enum, so a sequence never builds one there.

An externally tagged variant is read through the `VariantAccess` serde gives for it. Every other representation reads the variant from a deserializer of its content, through a seed that knows which variant its tag named. For an internally tagged enum, `annotated::__private::read_internally_tagged` reads the tag and buffers the other entries, and returns the variant the tag names, or the issue to report at the tag or at the enum. An adjacently tagged enum gets a visitor of its own, which reads the tag and the content as a struct of two fields. It reads content that follows a known tag through the seed, and buffers content that comes before it.

- With `collect_type_errors`, an adjacently tagged enum is buffered whole, as an externally tagged one is, and so is its content, so that content of the wrong type is an issue at the content's name.
- With `deny_unknown_fields`, an extra key is an unknown field, as for a struct. serde's derive reports it as an invalid value instead.

An enum with untagged variants buffers the whole value as `annotated::__private::Buffered`, and tries each reading on it by reference, through `ContentRefDeserializer`: the tagged reading first, if the enum has a tag, then the seed for each untagged variant. The buffer is never copied. Each attempt reports into a report of its own, which is appended once a variant is built, and dropped otherwise.

A variant with `deserialize_with` is read, as in serde's derive, through a type whose `Deserialize` calls the function. The function returns the variant's fields, which become the variant's slots, and its checking pass runs as for any variant. Every field counts as read by a function, so its nested values are checked with `Validate`. A skipped variant is left out of the variant names, of the bounds, and of the variants an untagged enum tries.

**A variant's rules** are kept as the struct-level rules of the variant's content. So both derives check them with the code a struct's rules get: `Validate` in the variant's match arm, and deserialization at the end of the variant's checking pass, once the variant could be built. In an untagged enum, they are reported for the variant that was built, with its other issues.

**Everything else works as for a struct:** generics and their bounds, borrowing, failing fast, and the equivalence with serde followed by `validate()`, which tests pin for each representation.

**Cost.** A struct reads exactly as before, since enums generate code of their own. An externally tagged enum buffers nothing, and the other representations buffer what serde buffers. Trying an untagged variant that can't be built may allocate for its issues, which are then dropped. serde allocates an error for it too.

### Sets

`each(...)` goes through a `HashSet` and a `BTreeSet` under both derives, `each(nested)` included, but the two follow different orders.

- **`Validate`** checks a set that already exists, so it goes through it as `HasElements` does: each element at its index in the set's iteration order. A `BTreeSet` iterates in its elements' order, and a `HashSet` in an arbitrary one, so there the index names the element only in that same set.
- **`Deserialize`** checks a set's elements as it reads them, each at its index in the input, in the order of the input. This is the one place where it doesn't report what serde followed by `validate()` would: the index in the input is what a client can act on, the set's own order is random for a `HashSet` and sorted for a `BTreeSet`, and an element that can't be built has no place in the set at all.

**How a set is read.** A field whose own type names a `HashSet` or a `BTreeSet`, alone or in an `Option`, and that has `each(...)` rules, is read as the list of its elements, through the paths a list is read through: serde's `Deserialize`, annotated's when `nested` is among the element rules, and the seeds that collect type errors, which name the set's type when serde's error doesn't say what was expected. A `Vec` accepts what a set accepts and fails as it fails, with the same `expecting`, so a body is refused as serde refuses it. The private trait `ReadAsAList` names the list, `Vec<T>`, and builds the set, so the derive takes no element type from the tokens.

- In the checking pass, before the field checks, each `each` rule of the field that checks more than nested values goes through the list with the code `Validate` runs, into a buffer of its own, made with `new_alike()`. The issues read inside the elements wait in `ElementIssues` for each element's `nested` rule, as for a list.
- The list then becomes the set, its elements inserted one by one in their order, as serde's own `HashSet` and `BTreeSet` insert them, so the first of two equal elements is kept. `BTreeSet::from_iter` would keep the last.
- In the field checks, the field's other rules check the set built, as after serde: `length` counts its distinct elements. Each `each` rule joins its buffer where it is written, as `nested` joins the issues of a value read with them, and an issue there is a failure of the field as anywhere else: the first rule the field breaks stops the others, unless `report_all`, a struct rule naming the field sees whether it passed, and the limit and failing fast apply as for any issue.
- `each(nested)` alone needs no buffer: the elements' issues were read into the field's own, in the order of the input, and the rule joins them as for a list.
- When an element can't be built, the list isn't either, and the field does what a list field does: its issues are reported, and its other rules skipped.

**A set annotated doesn't read** has no input order to follow, so it is checked in its own order, through `HasElements`, as `Validate` checks it: the field's default, or the struct's, when the key is absent, a skipped field's value, and what a function given to `deserialize_with` or `with` returns. A default taken by a field otherwise read as a list is checked into the same buffers, when it is taken, as a default's nested values are.

**What is refused, and why.** The derive sees a set by its name, as it sees an `Option`, so it can read the elements in their order only where the field's type names the set.

- An `each` that goes through a set inside another value, such as `Vec<HashSet<String>>` or `HashMap<String, BTreeSet<String>>` with `each(each(...))`, or a set in a `Box`, is a compile error at that `each` under `Deserialize`: the set is read by the `Deserialize` of what holds it, and its elements could be checked only in its own order. An `each` that stops at the set, `each(length(max = 3))` on a `Vec<HashSet<String>>`, goes through no set, and compiles. A field annotated doesn't read is left alone.
- A set behind a type alias would be read as a set, and checked in its own order without a word. So for a field read from the input whose `each` rules go through a collection of a name the derive doesn't know, the generated code asks whether it is a set, with the technique of [A nested value needs `nested`](#a-nested-value-needs-nested): `annotated::__private::Collection<T>` has an inherent constant `IS_A_SET`, `true`, for `HashSet<T, S>` and `BTreeSet<T>`, and the trait `NotASet` gives every other type the same constant, `false`. A `const` at the collection's type asserts that it is `false`, and its message says to write `HashSet` or `BTreeSet` in the field's type. A collection named as a list, a map or a `Box`, or one written otherwise than as a path, isn't asked about, so a field of a standard collection compiles as before.
- Both shapes compile under `Validate`, which has no input order to follow.
- What is left: a type that mentions a type parameter of the item isn't asked about, since a constant can't name one, so a field of a type parameter that a set stands for is checked in the set's order. So is a set behind a type alias inside another value, which isn't asked about either.

**Cost.** A set read this way allocates one list, whose elements are moved into the set once they are checked, where serde inserts each as it reads it. A field of any other type reads as before, with the same generated code. One whose `each` rules go through a collection of a name the derive doesn't know gets the constant above, which costs compile time alone.

### Entry points and the error

- `annotated::from_deserializer(deserializer) -> Result<T, DeserializeError<D::Error>>` starts at the root with `Report::new()`. `from_deserializer_limited_to` starts with `Report::limited_to`, and `from_deserializer_fail_fast` with `Report::failing_fast()`.
- `DeserializeError<E>` is a `#[non_exhaustive]` enum: `Format(E)` or `Issues(Issues)`. `issues()` returns the issues as a slice, which is empty for the format's own error, so a caller can read them without matching. The type implements `Display`, `Debug` and `std::error::Error`.
- The `json` feature adds `annotated::json::from_str` and `from_slice`. Like `serde_json::from_str`, they also reject characters after the JSON value.

### Values of the wrong type

By default, the first value of the wrong type ends deserialization with the format's error, as it does with serde. A streaming parser that has rejected a value part-way through can't skip to the end of it and carry on.

`#[annotated(collect_type_errors)]` on a struct reads each of its fields in two steps:

1. **Into a buffer.** The field is read into `Content`, a format-independent tree of the value: bool, integers, floats, char, string, bytes, unit, option, sequence or map. Strings and bytes are borrowed when the format lends them. `Content` accepts any well-formed value, with one exception: an enum written in a syntax the format has for enums. The shape of such a value can't be known before its type is, so it stays the format's error.
2. **From the buffer into the field's type**, through `ContentDeserializer`.

When the second step fails, the parser is already past the value. So the failure becomes `Problem::InvalidType` (code `invalid_type`) at the field, and deserialization goes on.

A key given twice, or an unknown key a struct denies, isn't a value of the wrong type: it stays the format's error, as without the option, at any depth. `WrongType` keeps the key, and the type that buffered the value makes the format's error for it. The format can place that error only where it is when the error reaches it, past the buffered value: `serde_json` places it there rather than at the key, and nowhere when the buffered value is the whole body, since none of its calls is left to place it.

**A value already buffered is read where it is.** A type nested in one that collects type errors is read from the buffer around it, at any depth, through any container and through types that don't collect type errors. When it collects type errors too, its fields read their values from that buffer where they are, instead of buffering them again. So the input is buffered once, by the outermost type that collects type errors, and a type nesting itself costs no more for each level than its own values.

- **Recognizing the buffer.** Rust has no specialization, and `TypeId` needs a type that borrows nothing, which a deserializer borrowing its input isn't. So before buffering a value, a type that collects type errors asks the deserializer for a newtype struct of a name of annotated's own, and annotated's buffer answers with an enum: its variant is the name of the value's kind, and its content is the value. Only a deserializer whose type bears the name of annotated's buffer is asked, since a format reads a newtype struct in its own syntax, such as RON's parentheses. The buffer of another version of annotated bears the same name, and answers as for any newtype struct, so the value is buffered again.
- **Its errors.** The buffer's error, `TypeError`, holds the `WrongType` found. Code reading in place knows it only as `D::Error`, which may borrow and so can't be downcast. Its source can: the `WrongType`, in a cell, so that it is moved out of the error rather than copied, and a value of the wrong type costs no more allocations than when it was buffered again.
- **An enum** that collects type errors is buffered whole, unless it is in annotated's buffer already, and then it is read where it is too. An internally tagged or untagged enum buffers what serde buffers, as [Enums](#enums) says, and the types inside it buffer their values again. The types inside an adjacently tagged one's content read their values where they are in the content's buffer.

**A value is read as serde's derive would read it.** serde's derive reads some values from a buffer of its own: the entries beside an internal tag, content that comes before an adjacent tag, the value of an untagged enum, and the keys left for a flattened field. Its buffer takes a few values the format doesn't: a unit, or a unit struct, from an empty map, so that an internally tagged newtype variant of `()` reads from its tag alone, and a unit struct from an empty sequence. It doesn't when it reads by reference, as an untagged enum does. So annotated's buffer, `ContentDeserializer`, reads each value as the reader serde's derive reads it from, which `ReadAs` names:

- `SerdesBuffer` where serde's derive takes the value out of its buffer, `SerdesBufferByReference` where it reads it by reference, and `TheFormat` where annotated buffers the value only to collect type errors, since serde's derive reads it from the format there. Each value inside the buffered one is read the same way.
- An enum in the buffer is a name, or a map of one entry, and each kind of variant reads its content as serde's buffer does, whichever reader it stands for: a struct variant from a map or a sequence, which is how a self-describing format such as JSON or MessagePack reads one too.
- A field or a variant is named by its index too, as serde's data model has it, where its reader takes one. serde's buffer takes an index written as a `u8` or a `u64`, and a format as its own reader does, which the buffer can't ask. So the buffer standing for a format takes an index, and an enum from a variant's index alone, when the format isn't human-readable. That is how MessagePack and JSON read one, but not every compact format: CBOR, as `ciborium` reads it, takes names alone.
- A value a type collecting type errors buffers again from one of annotated's buffers, inside an untagged enum say, is read as serde's buffer reads it, by reference or not as the buffer reads, since that is where serde's derive reads it from. Rust can't ask whether a deserializer is one of annotated's buffers, so the name of its type is compared, as for reading in place.

JSON writes every map key as a string. So a key written as a string is read as the integer or boolean its type asks for, as `serde_json` reads it. A well-typed body therefore reads the same with the option as without it.

**What the buffer can't hold.** `Content` holds a value as the format hands it to any type, and not the input's text. A format that reads a value otherwise for its own type hands it over in another form, which that type refuses in the buffer, as a value of the wrong type. `serde_json` hands over an integer beyond 64 bits as a float, which loses its digits, unless its `arbitrary_precision` feature is on. `rmp-serde` writes a 128-bit integer as 16 bytes, which only its own reader takes for one. `serde_json`'s `RawValue` reads the text of a value in the input, which the buffer doesn't keep. A test pins each.

`serde_json`, with its `arbitrary_precision` feature, hands any type a number that isn't a 64-bit integer as a map of one entry, a key of its own and the number's text, and reads the number as usual for a type that asks for one. annotated's buffer, standing for the format, does the same: it reads that map as the number a type asks for, a 128-bit integer whole, and hands it as a map to a type that keeps the text, such as `serde_json::Number`. Standing for serde's buffer, it refuses the map where a number is asked for, as serde's buffer does. Either way the map is found as the number it holds.

`Content` and `ContentDeserializer` are the crate's own and are kept private. serde has an equivalent, but it is private to serde.

`Problem::InvalidType` has two parameters:

- `expected` is serde's description of what the type accepts: `u8`, `a string`, `struct Address`. When serde's error doesn't say, it is the type's short name, and for an `Option`, the name of the type inside.
- `found` is the kind of value that was in the input: `boolean`, `integer`, `float`, `character`, `string`, `bytes`, `null`, `sequence` or `map`.

Its message is `must be {expected}, found {found}`.

- **An unknown variant.** A name that is no variant of an enum is a `Problem::UnknownVariant` instead, as [Enums](#enums) says.
- **A failure inside the field.** The value that failed may be inside the field: an element of a list, say, or a field of a nested struct that doesn't collect type errors. Then both parameters describe that inner value, as serde's message does.
- **The value is never included.** Nothing the client sent, a password for example, is echoed back.
- **Cost.** Buffering allocates once for each sequence, map, option or newtype in a field. Strings and bytes are borrowed when the format lends them, and moved when the format hands over its own copy. So a flat struct read from `serde_json` allocates no more than it does without the option. A value is buffered once however deeply types that collect type errors nest, so a struct nested sixty deep in itself allocates about as much as one nested once.
- **Formats.** It needs a self-describing format, such as JSON, YAML or TOML.

### Using it from a web framework

[`annotated-axum`](crates/annotated-axum) is an extractor for axum 0.8, `ValidJson<T>`:

- It reads the body with `annotated::json::from_slice`.
- Its rejection, `ValidJsonRejection`, holds annotated's `DeserializeError` as it came, not a response. As a response, it is the issues as `ProblemDetails`: 422 and an [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) `application/problem+json` body, whose `errors` member lists each issue's JSON Pointer, code, params and message. Anything else is problem details too, with the status axum's own `Json` answers it with (415, 413, 400 or 422), and a `detail` that says what is wrong and where, but never serde_json's message, which repeats the client's value.
- Problem details are the answer the crate recommends: a standard format, with codes and params for code that reacts to them, and messages for people. An app that answers issues its own way converts the rejection into an error type of its own, through axum's own ways of replacing a rejection, such as `#[from_request(via(ValidJson), rejection(ApiError))]`. So the crate has no setting for it.
- `ProblemDetails` converts from `Issues`, so a handler answers the issues `Validate::validate` finds with `?`. It converts from one `Issue` too, so an app answers a check of its own, like an email that is taken, in the same shape and without a report to hold it.
- `ProblemDetails` answers an app's other problems too, so its API has one shape of error. Beside the members RFC 9457 defines, a problem takes extension members of the app's own, as the RFC lets a type of problem have. They are kept in the order they were added, and never under a name the problem details already have a member under, so the JSON never has a name twice.
- A `pointer` is in RFC 6901's string form, `/age`, which a client reads without decoding it. RFC 9457's example writes the fragment of a URI, `#/age`, so an app whose clients read that asks for it with `with_pointers_as_uri_fragments`. The fragment is percent-encoded as RFC 6901's section 6 says, since a map's key comes from the input and can hold what a fragment can't.

## Rules in a JSON Schema

An API's document says what a request must look like, and its rules are part of that: `length(max = 50)` on a field is `maxLength: 50` in its schema. With the `json-schema` feature, annotated writes a type's rules into the JSON Schema that a schema library generated for it.

- **It generates no schema.** A schema library already knows a type's fields and their types. annotated adds what only the rules know.
- **It depends on no schema library.** It writes into a schema held as JSON, a `serde_json::Map`. An OpenAPI 3.1 schema is a JSON Schema, and a library that generates one can turn it into JSON and read it back.
- **It costs nothing unless asked for.** Without the feature, the derives generate exactly what they generate today.

It is built in three layers, and each can be used without the next.

### A rule says what it requires

`Rule::problem` answers the problem that every value breaking the rule has, or `None` when the rule can't say:

- **A built-in rule's problem describes the rule.** It holds the rule's parameters and never the value checked. `length().max(50)` answers a `Problem::Length` of at most 50, counted in `LengthUnit::Chars` for a `String` and in `LengthUnit::Elements` for a `Vec`.
- **It holds a bound as exactly as the rule compares against it.** A failed check reports an `f32` bound as the decimal a person reads, `0.1`, and `Rule::problem` as the `f64` it widens to, `0.10000000149011612`, since that is the value a value is compared with and a schema must not be tighter than it.
- **A rule with nothing to require answers `None`:** a `length` or a `range` with no bounds.
- **`custom(f)` answers `None`**, which is the method's default. So does a rule of your own, until it implements `problem`.

The method needs no feature, so a crate of rules can implement it without turning one on.

### A type's rules, as data

With the feature on, `Validate` and `Deserialize` each have a `rules()` function, and both derives implement it for a struct. It returns the type's `Rules`: one `FieldRules` for each field that has rules, in the order the fields are declared.

- **`FieldRules`** holds the field's name, as serde reads it, whether the field takes a default when the input lacks it (`#[serde(default)]` on the field or on its struct, unless `required` asks for the key of an `Option`), and the `ValueRules` of its value.
- **`ValueRules`** holds what the rules require of one value:
  - Whether the value is an `Option`. `required` then asks for the field's key and accepts `null`, and every other rule checks the value inside.
  - The problem of each rule that says one, in the order the rules are written.
  - The `ValueRules` of its elements, from `each(...)`. Several `each(...)` on a field are described together.

What the data leaves out:

- **A field whose rules don't check what the input holds.** A field read by a function (`deserialize_with`, `with`) has rules that check what the function returned, and a skipped field isn't in the input. Neither is listed.
- **A flattened field**, for now. Its rules belong in its parent's schema. Nor the field of a transparent struct, which has no name of its own: its rules belong in the struct's schema itself.
- **`nested`, `not_nested`, `custom(...)`, a rule across fields and `message`.** A nested type has rules of its own, under its own `rules()`.
- **Enums**, for now. `rules()` answers no fields for one.

A type that implements `Validate` or `Deserialize` by hand answers no fields, unless it implements `rules()` too. The function is on both traits because a type can derive either. A type that derives both answers the same from each, and a call that could mean either says which: `<Member as Validate>::rules()`.

**How the derive asks.** It calls `Rule::problem` on the rule it builds for each check, for the type that check is given: the field's type, the type inside its `Option`, or its element type as `HasElements` names it. So a rule over a capability trait answers for the right type, as `length` does. A rule that can't check that type is already a compile error where the field is checked, and so is `each(...)` on a value without elements. `rules()` asks through traits picked by autoref, which answer nothing in those cases, so the mistake is reported once.

### Writing the rules into a schema

`annotated::json_schema::write_rules(&rules, schema)` takes the JSON Schema of the type the rules belong to. For each field, it adds to the property of that name what the field's rules require. The property is looked for among the schema's `properties`, then among those of its `allOf` members, at any depth, since a schema library may document a struct as `allOf`: utoipa does for one with a flattened field.

**The schema never rejects a value the rules accept.** Where no keyword says exactly what a rule requires, a looser one is written, or none.

| Problem | Written on | Keywords |
|---|---|---|
| `Required` | an `Option` | None, so `null` stays allowed. The field takes no default, so its name is added to the object's `required` |
| | a string, an array, an object | `minLength: 1`, `minItems: 1`, `minProperties: 1` |
| | a field without a default | Its name is added to the object's `required` |
| `Length` in chars | a string | `minLength`, `maxLength` |
| `Length` in elements | an array, an object | `minItems` and `maxItems`, `minProperties` and `maxProperties` |
| `Length` in bytes | a string | `maxLength`, since a string has no more chars than bytes. `minLength` of a quarter of the shortest, rounded up, since a char takes up to four bytes |
| `Length` in graphemes | a string | `minLength`, since a grapheme has one char or more. No `maxLength` |
| `Range` | an integer, a number | `minimum`, `maximum`, when the bounds are numbers |
| `Email` | a string | `format: email` |
| `Url` | a string | `format: iri`, since the rule accepts international characters |
| `Ipv4`, `Ipv6` | a string | `format: ipv4`, `format: ipv6` |
| `Pattern` | a string | `pattern`, as written |
| `Contains`, `Prefix`, `Suffix` | a string | `pattern`, with the text escaped, and anchored for a prefix or a suffix |

- **"Written on" goes by the schema's own `type`.** A keyword is written only where the schema says the value is of the type that keyword constrains. So a `length` on a `Vec<u8>` that is documented as a base64 string writes nothing.
- **Elements.** What `each(...)` requires is written the same way into `items` for an array, and into `additionalProperties` for an object, when that is a schema.
- **A keyword already in the schema is never loosened.** A maximum keeps the smaller of the two values, and a minimum the larger. A `format` already there is kept. A schema has room for one `pattern`, so a second one goes into `allOf`.
- **A `required` that isn't a list is left as it is.** The field's name can't be added to it, so the rule is returned as unwritten, at the field's property, for `NoSchema`. The same goes for an `allOf` that isn't a list when a second `pattern` needs it.
- **Nothing is written** for `Ip`, which no single format covers, for a problem of your own, for a field the schema has no property for, or for a property that is a `$ref`: the schema it refers to isn't followed, for now.
- **What isn't written is returned.** `write_rules` returns an `UnwrittenRule` for each problem it couldn't write: the JSON Pointer where its keyword belongs, the problem, and a `Reason`. `NoSchema` when there is no subschema there, or the object's `required` or `allOf` isn't a list to add to, `Reference` for a `$ref`, `OtherType` when the subschema isn't of a type the rule constrains, `NoKeyword` when no keyword says what the rule requires, as for `Ip` or a `length` in graphemes with only a maximum. Which of them a document can do without is the caller's choice: annotated never panics or logs for it.
- **Writing the same rules again changes nothing.**
- **The keywords** are those of JSON Schema 2020-12, which OpenAPI 3.1 uses. OpenAPI 3.0's `nullable` isn't understood.

Where a schema says something a little different from the rule:

- **`range` on an `f32`** writes each bound as the `f64` it widens to, `0.10000000149011612` for `0.1`, since that is the value the rule compares against. The decimal `0.1` would be a `maximum` below values the rule accepts.
- **`pattern`** is copied as written. The rule reads it as the `regex` crate does, and a schema's reader as ECMA-262 says. The two differ at the edges: `\d` is any Unicode digit for the rule, and `0` to `9` in a schema.
- **`format`** names a kind of string and leaves its details to the reader. annotated's email address is HTML's, not RFC 5321's, and its URL is mostly narrower than an IRI: it has an authority and one of the accepted schemes. But it takes `[`, `]` and `|` in a query or a fragment, which an IRI has percent-encoded.
- **`required` on a type of your own** that implements `Required` writes the keyword above when the type's schema is a string, an array or an object, whatever the type counts as present.

### Using it from a schema library

[`annotated-utoipa`](crates/annotated-utoipa) writes the rules into an OpenAPI document that utoipa 6 generated. `json_schema` keeps to JSON Schema, and what is particular to utoipa stays in that crate:

- **Finding the schema.** `write_rules_of::<T>` looks among the document's components for the schema named `T::name()`, and writes `annotated::Deserialize::rules`. utoipa names a generic type's schema after its arguments, `Page_Address`, which `name()` doesn't know, and a type that only derives `Validate` has its rules in `Validate::rules`, so `write_rules` takes the rules and the name, in the order `json_schema::write_rules` takes the rules and the schema.
- **Writing into it.** `json_schema::write_rules` stays the one place that knows what keyword a rule writes, so the crate doesn't copy that knowledge. utoipa's schema becomes JSON, which utoipa's `Serialize` writes as the document will say it, and `json_schema::write_rules` writes into a copy. The two are compared, and each keyword the copy adds or tightens is set at its JSON Pointer in utoipa's typed schema: on the `Object` there, or the `Array` for `minItems` and `maxItems`, walking through `properties`, an `Array`'s `items`, an `Object`'s `additionalProperties` and an `AllOf`'s members. Nothing else in the document is touched.
- **Never reading a schema back.** utoipa's `Deserialize` loses what it can't read: a schema it can't read inside an `items` turns the list into an `Object` without `items` or `maxItems`, and a `serde_json::Value` field, documented as `{}`, makes the whole struct unreadable. So the schema is edited in place, and a `format` is the only value read through utoipa's types, as a `SchemaFormat`, which reads any string.
- **What utoipa's schema can't hold.** A keyword its type has no field for, or a place the walk can't reach, is left out and reported at its pointer. The one annotated writes today is the `allOf` a second `pattern` goes into, since utoipa's schema of a string has no `allOf`. It isn't restructured into an `allOf` of its own: a property that is a composed schema breaks clients generated from the document, so it stays a string with its first pattern.
- **Checking what utoipa kept.** Afterwards the typed schema becomes JSON again and is compared with the copy, numbers as numbers since utoipa writes `1.0` as `1`, and what still differs is reported too, so nothing is lost without a report. An extension of the schema that holds a keyword is one such difference: utoipa writes it over the field. Writing the same rules a second time changes nothing and reports the same.
- **The report.** Each `Unwritten` names the schema it is about and the JSON Pointer of the place in it, since a caller writes the rules of many types and reports them together. Its `Reason` is a rule annotated couldn't write, a type the document has no schema for, or a keyword utoipa's schema can't hold. Like `json_schema::write_rules`, the crate never panics or logs for them: the caller decides. An empty report means that every rule annotated describes as data is in the document, not that the document says everything the type requires.
- Each type is named once, where the document is built. With utoipa-axum, that is after the routes have added their schemas.

## Crates and features

| Crate | What it holds | Depends on |
|---|---|---|
| `annotated` | The `Validate` trait, issues, problems and paths, the built-in rules, and collecting deserialization | `annotated-derive`, which it re-exports, and the optional dependencies its features add |
| `annotated-derive` | The `Validate` and `Deserialize` derive macros. Derive macros have to live in a crate of their own | `syn`, `quote`, `proc-macro2` and `serde_derive_internals`. Its `regex` feature adds `regex`, to build patterns at compile time. Its `json-schema` feature makes the derives implement `rules()` |
| `annotated-axum` | `ValidJson<T>`, an axum extractor, its rejection, and RFC 9457 problem details | `annotated` with `json`, `axum` 0.8, `mime`, `serde` and `serde_json` |
| `annotated-utoipa` | `write_rules_of` and `write_rules`, which write rules into a document utoipa generated | `annotated` with `json-schema`, `utoipa` 6 and `serde_json` |

Each crate built on annotated works with one major version of its library, or one minor version before 1.0, so it can rely on what that version does. It has a version of its own, and a new version of its library comes with a new version of the crate.

| Feature of `annotated` | Dependency it adds | What it enables |
|---|---|---|
| `serde`, on by default | `serde` | The `Deserialize` trait and derive, `from_deserializer`, and `Serialize` for `Issues`, `Issue`, `Path`, `PathSegment`, `Problem` and `ParamValue` |
| `json` | `serde_json` | `annotated::json`. It turns on `serde` too |
| `regex` | `regex` | The `pattern` rule |
| `unicode` | `unicode-segmentation` | `length` counted in graphemes |
| `json-schema` | `serde_json` | `rules()` on both traits and in both derives, `Rules`, and `annotated::json_schema` |

## Tests

- **Unit tests** sit beside each rule and each piece of the error model.
- **Integration tests** in `crates/annotated/tests/` use the derives from the outside. They pin what a struct accepts and the issues it reports, comparing whole values.
- **Compile-fail tests** in `crates/annotated/tests/ui/` pin every error the derives emit, including its span. `trybuild` runs them on the stable toolchain only: compiler output differs between versions, so the MSRV job skips them.
- **Doc tests** are the examples in the docs, so every example compiles and runs. The README's test runs as a copy in `tests/json.rs`. Change both together.
- **The crates built on annotated** are tested through their library: annotated-axum sends requests to an axum `Router`, and annotated-utoipa reads the schemas of a document utoipa derived. Each keyword annotated writes has a test that utoipa keeps it.
- **Property tests** check that the `url` rule agrees, on generated text, with [`iri-string`](https://crates.io/crates/iri-string), a strict RFC 3986 and RFC 3987 validator, and with the rule's departures from the RFCs.
- **`serde_json`'s features.** `arbitrary_precision` and `raw_value` change `serde_json` for every crate built with it, so their tests are a workspace of their own, [`serde-json-features`](serde-json-features), run with `cargo test --manifest-path serde-json-features/Cargo.toml`, in a CI job of their own.
- **Differential tests** in `tests/deserialize_as_serde.rs` pin the promise that a body with no issue reads as serde's derive reads it. Each shape, a struct, an enum in each tagging, flattened fields, `Option`s and sets, is declared once and derived by serde and by annotated, with and without `collect_type_errors`, and each reads a table of bodies in JSON and in MessagePack. Both read the same value or both refuse the body, but for the differences the table lists as known, each with the reason.
