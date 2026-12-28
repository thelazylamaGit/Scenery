# Scenery Watch

Tells when files change, for programs that reload them as they run.
Stylesheets (`scenery_ui`'s `hot-reload`) and scenes
(`scenery::Window::run_file`) both use it. It knows nothing of what is in the
files.

```rust
let (mut watcher, changes) = Watcher::new()?;
watcher.watch("scene.rhai");
for change in changes {
    println!("{} changed", change?.display());
}
```

The system tells of changes, so nothing runs until there is one. A file is
told of once it has been left alone for 50 ms, as saving one can be several
writes. Folders are watched rather than files, as many editors save by putting
a new file in the old one's place.
