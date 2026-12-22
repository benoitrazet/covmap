covmap is set up in `spec/` with a connection `apimap` mapping the HTTP
API spec (`spec/api.md`) to its Rust handlers (`impl_rs/handlers.rs`).
Every endpoint is linked to its handler.

Three questions:
1. How does the **DELETE** endpoint map to the implementation — what
   handler realizes it, and where is it?
2. Authentication is a cross-cutting concern. Which parts of the spec
   involve authentication, and where are they implemented?
3. Review `api.md` and `errors.md` together. Which implementation segment is
   a fan-in hub, and what does the error-contract mapping note say?

Answer from covmap's output — don't re-read the whole files by hand.
