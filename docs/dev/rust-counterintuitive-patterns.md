# Rust Patterns That Feel Wrong But Aren't

A collection of counterintuitive idioms, ownership tricks, and borrow checker judo
— derived from Antoine Vandecrème's closure/async closure desugaring series and
battle-tested practices that contradict the "obvious" approach.

---

## 1. Sometimes You Should Just Clone

The Rust community has a reflexive aversion to `.clone()`. It shows up in code reviews
like a moral failing. But cloning is a tool, not a sin.

**The trap:** You spend 45 minutes wrestling with lifetimes to avoid a single `.clone()` on a
32-byte struct that gets called once during initialization.

**The reality:** If the alternative to `.clone()` is introducing a lifetime parameter
that infects three layers of your architecture, clone wins. Lifetime parameters are
viral — they propagate upward through every struct and impl that touches the borrowed
data. In a DDD/CQRS codebase, a single `'a` on a value object can cascade into your
aggregate root, your repository trait, your command handler, and your application
service.

```rust
// Fighting the borrow checker — lifetime infection spreading everywhere
struct OrderLine<'a> {
    product_name: &'a str,
    // Now Order needs 'a, now OrderRepository needs 'a, now...
}

// Just own it
struct OrderLine {
    product_name: String,
}
```

**When cloning is genuinely cheap:**

- Anything that implements `Copy` (integers, floats, bools, small structs of `Copy` types)
- `Arc::clone()` — it's just a reference count increment, not a deep copy
- `Rc::clone()` — same deal
- Small `String`s and `Vec`s in non-hot-path code

**When cloning actually hurts:**

- Inside tight loops processing millions of items
- Large allocations (`Vec<Vec<String>>`, deep trees)
- When it masks a design problem (cloning to satisfy the borrow checker usually
  means you're modeling ownership wrong)

---

## 2. `move` Doesn't Change What Your Closure Can Do

This is the single most misunderstood keyword in Rust. From the desugaring in
Vandecrème's closure article, we can see exactly why.

A `move` closure and a non-`move` closure that use a captured variable the same
way implement **the exact same `Fn`/`FnMut`/`FnOnce` traits**. The `move` keyword
only changes the capture mode (reference → owned), not the closure's calling semantics.

| | `Fn` | `FnMut` | `FnOnce` |
|---|---|---|---|
| Capture by `&T` | ✅ | ✅ | ✅ |
| `move` + read only | ✅ | ✅ | ✅ |
| Capture by `&mut T` | ❌ | ✅ | ✅ |
| `move` + mutate | ❌ | ✅ | ✅ |
| Capture by value (consume) | ❌ | ❌ | ✅ |
| `move` + consume | ❌ | ❌ | ✅ |

**The desugared proof:** When the compiler sees `move || by_ref(&data)`, it generates
a struct with `data: String` (owned) but still implements `Fn` because the body only
needs `&self.data`. Without `move`, the struct has `data: &'a String` and implements
the same `Fn`. The trait is determined by what the body *does*, not how the value
got there.

**Practical implication:** When `thread::spawn` demands `move`, it's not asking you
to consume your data — it's asking the closure to own its captures so they live long
enough. Your closure can still implement `Fn` inside that `move`.

---

## 3. Return Captured Values From Closures Instead of Cloning

This trick from the clone-avoidance article is underused. When you need to `move`
a value into a closure (e.g., for `thread::spawn`) but also need the value afterward,
the instinct is to clone before the closure. Instead, have the closure return the
value alongside its result:

```rust
// Instinct: clone before the closure
let config = load_config();
let config_clone = config.clone(); // potentially expensive
let result = thread::spawn(move || process(&config_clone))
    .join()
    .map_err(|_| anyhow::anyhow!("thread panicked"))?;
// still have `config` here

// Better: return the value back out
let config = load_config();
let (config, result) = thread::spawn(move || {
    let result = process(&config);
    (config, result) // give it back
})
.join()
.map_err(|_| anyhow::anyhow!("thread panicked"))?;
// config returned to us, zero clones
```

This works because ownership transfers *into* the closure via `move`, then transfers
*out* via the return value. The value is never duplicated. It's a zero-cost ownership
round-trip.

**Where this breaks down:** When the closure is called multiple times (`FnMut`/`Fn`),
you can't return the owned value because you'd need it again on the next call. This
pattern is specifically for `FnOnce` / single-invocation scenarios.

---

## 4. Async Closures Need Two Futures, Not One

This is the non-obvious insight from the async closure desugaring. When you implement
`AsyncFnOnce` + `AsyncFnMut` (or `AsyncFn`), the compiler generates **two different**
**future types** — `CallOnceFuture` and `CallRefFuture`.

**Why?** Because `async_call_once` takes `self` (owned), so its future can own the
captured data. But `async_call_mut` takes `&mut self`, so its future can only borrow
the captured data. These are structurally different types with different lifetimes.

```rust
// CallOnceFuture — owns the captured String
struct GreeterOnceFuture<'world> {
    hello: String,        // owned
    world: &'world str,
    state: FutureState,
}

// CallRefFuture — borrows the captured String
struct GreeterRefFuture<'hello, 'world> {
    hello: &'hello String, // borrowed
    world: &'world str,
    state: FutureState,
}
```

**The consequence you can't call `async_call_once` from `async_call_mut`:**

```rust
// This won't compile — self is borrowed, can't move it
extern "rust-call" fn async_call_once(mut self, args: (&str,)) -> Self::CallOnceFuture {
    self.async_call_mut(args) // ERROR: return type lifetimes don't match
}
```

**Practical takeaway:** If you're writing higher-order async functions that accept
closures, think carefully about whether you need `AsyncFn`, `AsyncFnMut`, or `AsyncFnOnce`.
Each carries different constraints on the futures they produce. For most async handler
patterns (HTTP handlers, message processors), `AsyncFn` is what you want — it lets
the closure be called repeatedly with shared access to its captures.

---

## 5. Prefer `Cow<'_, str>` When You Don't Know Yet

The typical Rust beginner learns `&str` vs `String` as a binary choice. But `Cow` (Clone on
Write) is the actual correct answer in many interfaces, especially in library code:

```rust
use std::borrow::Cow;

// Instead of two functions or a generic
fn process_name(name: Cow<'_, str>) -> String {
    if name.contains(' ') {
        // We needed to allocate anyway
        name.into_owned()
    } else {
        // Zero allocation — just borrows
        format!("user_{name}")
    }
}

// Both work
process_name(Cow::Borrowed("alice"));
process_name(Cow::Owned(String::from("alice")));

// Even cleaner with .into()
process_name("alice".into());
process_name(String::from("alice").into());
```

**Why this is counterintuitive:** It feels like premature abstraction. It's not.
`Cow` makes your API honest — it says "I might need to own this, I might not" instead
of forcing the caller to guess.

**Where this shines in practice:** Error messages, configuration values, serialization
boundaries, anything where the data *might* be static (`&'static str`) or *might*
be computed (`String`).

---

## 6. `Arc` Is Not a Code Smell

The Rust community sometimes treats `Arc<T>` like a concession — as though reaching
for it means you failed to model ownership correctly. In concurrent systems
(BTP inference coordination, async web handlers, actor-based architectures), `Arc`
is the *correct* model of ownership: multiple owners with shared, immutable access.

```rust
// "Purist" approach — lifetime gymnastics
struct ConnectionPool<'a> {
    config: &'a Config,
    // Now everything that holds a ConnectionPool needs 'a
}

// Pragmatic approach — shared ownership
struct ConnectionPool {
    config: Arc<Config>,
    // No lifetime infection. Clone the Arc freely.
}
```

**The mental model shift:** `Arc` isn't "I couldn't figure out the lifetimes." It's
"this value has no single owner, and that's a legitimate architectural fact."

`Arc::clone()` is an atomic increment. On modern hardware, that's ~1-2 nanoseconds.
If you're cloning an `Arc` in a hot loop processing millions of items per second,
maybe reconsider. Otherwise, it's free.

---

## 7. Newtypes Should Almost Always Be `Copy`

From the clone-avoidance article: if your newtype wraps a `Copy` type, derive `Copy`.
This seems obvious, but it's routinely forgotten — especially for ID types, which are
the most common newtypes in domain-driven code:

```rust
// Without Copy — every pass requires explicit ownership management
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct OrderId(u64);

fn process(id: OrderId) { /* ... */ }

let id = OrderId(42);
process(id);
// process(id); // ERROR: value moved

// With Copy — the borrow checker stops caring
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct OrderId(u64);

let id = OrderId(42);
process(id);
process(id); // Fine. It's just 8 bytes on the stack.
process(id); // Still fine.
```

**The general rule:** If every field is `Copy`, your struct should be `Copy` unless
there's an explicit semantic reason it shouldn't be (e.g., it represents a unique
handle that shouldn't be duplicated).

**Common types that should almost always be `Copy`:**

- ID wrappers around integers or UUIDs
- Enum variants with no heap-allocated data
- Coordinate/point types
- Measurement types (temperature, distance, currency amounts)
- Configuration flags

---

## 8. `into_iter()` vs `iter()` — The Default Is Wrong

Most Rust developers default to `for item in &collection` or `.iter()` out of caution,
then clone inside the loop body when they need ownership. This is backwards.

**The rule of thumb:** If you don't need the collection after the loop, use `into_iter()`
(or just `for item in collection`). You get owned values for free. If you *do* need
the collection afterward, use `.iter()`.

```rust
let names: Vec<String> = get_names();

// Common but wasteful — borrows then clones
let uppercased: Vec<String> = names.iter()
    .map(|n| n.to_uppercase()) // allocates new String anyway
    .collect();
// names is still alive but we don't use it

// Better — consumes the vec, no unnecessary borrow
let uppercased: Vec<String> = names.into_iter()
    .map(|n| n.to_uppercase())
    .collect();
```

**The deeper point:** `.iter().map(|x| x.clone())` is almost always a signal that
you should be using `.into_iter()` instead. If you're cloning every element, you're
paying the cost of ownership transfer *plus* the original borrow — strictly worse
than just taking ownership.

---

## 9. The Async State Machine Is Just a Struct You Could Write Yourself

The most valuable meta-insight from the async closure articles: there's nothing magic
about `async`/`.await`. The compiler generates a state machine (an enum of await points)
stored in a struct that implements `Future`. The `poll` method pattern-matches on the
current state and advances it.

```rust
// What you write:
async fn fetch_and_parse(url: &str) -> Data {
    let response = http_get(url).await;     // await point 1
    let text = response.text().await;        // await point 2
    parse(text)
}

// What the compiler produces (conceptually):
enum FetchAndParseState {
    Initial,
    AwaitingHttpGet { future: HttpGetFuture },
    AwaitingText { future: TextFuture },
}
```

**Why this matters practically:**

1. **Debugging:** When you see a cryptic future-related error, you're really looking
   at a struct ownership problem. The captured variables live in that struct. If
   something can't be `Send`, it's because a field of that generated struct isn't
   `Send`.

2. **Performance reasoning:** Each `.await` point adds a variant to the enum. The
   future struct is the size of the largest variant. Ten `.await` points with large
   temporaries can produce a surprisingly large future.

3. **The `Send` bound mystery:** When `tokio::spawn` complains your future isn't
   `Send`, it means one of the values alive *across* an `.await` point isn't `Send`.
   The fix is to scope the non-`Send` value so it's dropped before the `.await`:

```rust
// Won't compile — MutexGuard isn't Send, lives across .await
async fn bad() -> Result<()> {
    let Ok(guard) = mutex.lock() else {
        return Err(anyhow::anyhow!("mutex poisoned"));
    };
    do_async_thing().await; // guard is alive here
    Ok(())
}

// Compiles — guard dropped before .await
async fn good() -> Result<()> {
    {
        let Ok(guard) = mutex.lock() else {
            return Err(anyhow::anyhow!("mutex poisoned"));
        };
        // use guard
    } // guard dropped
    do_async_thing().await;
    Ok(())
}
```

---

## 10. Stop Parameterizing Everything — Use `impl Trait` in Arguments

Rust's generics are powerful, but over-parameterization is a real problem in codebases
that grow past a few thousand lines. Every `<T: SomeTrait>` is a contract your entire
call chain has to satisfy.

```rust
// Over-parameterized — T infects everything
fn process<T: AsRef<str>>(input: T) -> String {
    input.as_ref().to_uppercase()
}

// Simpler — same behavior, less noise
fn process(input: impl AsRef<str>) -> String {
    input.as_ref().to_uppercase()
}

// Often simplest — just take what you need
fn process(input: &str) -> String {
    input.to_uppercase()
}
```

**When generics earn their keep:** When the type parameter appears in the return type,
when you need to name it for trait bounds on associated types, when you're writing a
library crate's public API. In application code (binaries, command handlers, services),
`impl Trait` or concrete types are almost always clearer.

**The `dyn Trait` alternative:** In cases where you need runtime polymorphism
(plugin systems, heterogeneous collections, reducing monomorphization bloat),
`Box<dyn Trait>` is the right call. The vtable dispatch cost is ~2ns. Your code's
readability improvement is worth far more than that.

**Object safety caveat:** `impl Trait` in argument position makes a function
non-object-safe. If your trait needs to be used as `dyn Trait` (e.g., port traits
in hexagonal architecture), you must use explicit generics or concrete types:

```rust
// NOT object-safe — can't use as dyn MyTrait
trait MyTrait {
    fn process(&self, input: impl AsRef<str>);
}

// Object-safe — works with dyn MyTrait
trait MyTrait {
    fn process(&self, input: &str);
}
```

---

## 11. `thiserror` for Libraries, `anyhow` for Binaries — But Know Why

This is common advice, but the reasoning matters more than the rule:

- **`thiserror`** generates `From` impls and `Display` for your error enums. It forces
  you to enumerate failure modes. This is what downstream consumers need — they want
  to match on your errors.

- **`anyhow`** erases the error type into a single `anyhow::Error`. This is what
  application code needs — you're not going to match on a database error in your CLI's
  `main()`. You're going to print it and exit.

**The counterintuitive part:** Many Rust developers use `thiserror` everywhere because
it feels more "proper." But in a binary crate, exhaustive error enums are often wasted
effort. Nobody outside your crate will ever match on them. Use `anyhow`, add
`.context("what was happening")`, and move on.

```rust
// In a library crate — be specific
#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("key derivation failed: {0}")]
    KeyDerivation(#[from] argon2::Error),
    #[error("decryption failed: ciphertext integrity check failed")]
    DecryptionFailed,
    #[error("unsupported algorithm: {0}")]
    UnsupportedAlgorithm(String),
}

// In a binary crate — be pragmatic
fn encrypt_file(path: &Path) -> anyhow::Result<()> {
    let data = fs::read(path)
        .context("reading input file")?;
    let key = derive_key(&passphrase)
        .context("deriving encryption key")?;
    // ...
    Ok(())
}
```

---

## 12. The Borrow Checker Is Telling You Something About Your Design

The final counterintuitive pattern is meta: **when the borrow checker makes something**
**hard, it's often because your ownership model is wrong — not because Rust is being difficult.**

If you find yourself:

- Adding lifetime parameters to more than two levels of your type hierarchy → you probably need owned data or `Arc`
- Cloning inside every method call → you probably need to restructure who owns what
- Using `RefCell` / `Mutex` everywhere → you probably have shared mutable state that
  should be restructured into a message-passing or event-driven architecture
- Fighting `Pin` in async code → you probably have a self-referential structure that
  should be broken into separate allocations

The borrow checker isn't a puzzle to be solved. It's a design feedback mechanism.
The path of least resistance through the borrow checker is usually the path of best
architecture.

---

## 13. `LazyLock` Over `lazy_static!`

As of Rust 1.80, `std::sync::LazyLock` is stable. Stop reaching for the `lazy_static!` macro:

```rust
// Old way — external dependency, macro magic
lazy_static! {
    static ref CONFIG: Config = load_config();
}

// New way — stdlib, no macro
use std::sync::LazyLock;

static CONFIG: LazyLock<Config> = LazyLock::new(|| load_config());
```

**Why this matters:**

- One fewer dependency
- No procedural macro compilation overhead
- Clearer semantics — it's just a type, not macro expansion
- Works with `const` contexts where possible

For single-threaded lazy initialization, use `std::cell::LazyCell` instead.

---

## 14. `#[expect]` Over `#[allow]` for Temporary Suppressions

Rust 1.81 introduced `#[expect(lint)]` as the preferred way to suppress lints temporarily (edition-independent):

```rust
// Old way — silently becomes dead code when the lint no longer fires
#[allow(dead_code)]
fn temporary_scaffolding() { }

// New way — compiler warns when the suppression becomes unnecessary
#[expect(dead_code)]
fn temporary_scaffolding() { }
```

**The difference:** `#[allow]` silently suppresses forever. `#[expect]` warns you
when the lint no longer fires, so you can clean up the attribute. This prevents the
codebase from accumulating stale `#[allow]` attributes that no longer do anything.

**When to use which:**

- `#[expect]` — temporary suppressions and work-in-progress code
- `#[allow]` — permanent, intentional deviations (rare in well-designed code)

---

## 15. Object-Safe Async Traits Without `async-trait`

The `async-trait` crate was essential before Rust 1.75, but native async in traits
is now stable. However, making async traits object-safe still requires care:

In codebases that rely heavily on `Arc<dyn Trait>` ports/adapters (hexagonal architecture),
`async-trait` can still be a pragmatic choice because it hides boxed-future boilerplate
while keeping traits object-safe.

```rust
// Native async — NOT object-safe (returns impl Future)
trait MyPort {
    async fn process(&self) -> Result<()>;
}

// Object-safe — explicit boxed future
use std::pin::Pin;
use std::future::Future;

trait MyPort: Send + Sync {
    fn process(&self) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>>;
}

// Implementation helper
impl MyPort for ConcreteAdapter {
    fn process(&self) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            // async implementation here
            Ok(())
        })
    }
}
```

**Why this pattern matters:** In hexagonal architecture, port traits are often used
as `dyn Trait` for dependency injection. The boxed future approach maintains object
safety while still allowing async implementations.

**The tradeoff:** One heap allocation per call. For port traits called occasionally
(HTTP handlers, database operations), this is negligible. For hot paths (audio
processing, tight loops), consider concrete types or `impl Trait` instead.
