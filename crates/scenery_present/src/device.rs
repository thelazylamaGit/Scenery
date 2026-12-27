//! Which GPU backend frames are drawn on, the device it opens on it, and the
//! Vulkan pipeline cache it keeps between runs. The crate's `GPU.md` says
//! why, with measurements, and how to change them.

use std::path::PathBuf;

/// The environment variable naming the pipeline cache's directory, or
/// `off` to keep no cache.
pub const PIPELINE_CACHE_VARIABLE: &str = "SCENERY_PIPELINE_CACHE";

/// The backend sets to try, in order: `WGPU_BACKEND` alone when it's set,
/// otherwise Vulkan, then the platform's other native backends, then GL,
/// each holding only the backends this build of wgpu has: without
/// MoltenVK, macOS has no Vulkan, and an instance of none can't make a
/// surface.
///
/// Vulkan goes first because its drivers keep compiled pipelines between
/// runs, where wgpu's DX12 backend compiles every shader again at each
/// launch. Each set gets its own instance, made only when the sets before
/// it found no device, because an instance loads the drivers of every
/// backend it holds, and those of a backend left unused still cost
/// startup time and memory.
pub(crate) fn backend_tiers() -> Vec<wgpu::Backends> {
    if let Some(named) = wgpu::Backends::from_env() {
        return vec![named];
    }
    let built = wgpu::Instance::enabled_backend_features();
    let vulkan = wgpu::Backends::VULKAN;
    let gl = wgpu::Backends::GL;
    let other = wgpu::Backends::all() - vulkan - gl;
    [vulkan, other, gl]
        .into_iter()
        .map(|tier| tier & built)
        .filter(|tier| !tier.is_empty())
        .collect()
}

/// An instance holding only `backends`, with wgpu's flags and backend
/// options from the environment (`WGPU_*`).
pub(crate) fn instance(backends: wgpu::Backends) -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        display: None,
        backends,
        flags: wgpu::InstanceFlags::from_build_config().with_env(),
        memory_budget_thresholds:
            wgpu::MemoryBudgetThresholds::default(),
        backend_options: wgpu::BackendOptions::from_env_or_default(),
    })
}

/// The adapter frames are drawn on, and the device opened on it.
pub(crate) struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Opens a device on the adapter `instance` offers for `surface`, or
    /// the one `WGPU_ADAPTER_NAME` or `WGPU_POWER_PREF` asks for. `None`
    /// if there's none, or it can't open a device.
    pub(crate) fn open(
        instance: &wgpu::Instance,
        surface: &wgpu::Surface<'_>,
    ) -> Option<Self> {
        let adapter = pollster::block_on(
            wgpu::util::initialize_adapter_from_env_or_default(
                instance,
                Some(surface),
            ),
        )
        .ok()?;
        // Optional: Vello clears textures with the first when it can, and
        // the second keeps compiled pipelines between runs.
        let wanted = wgpu::Features::CLEAR_TEXTURE
            | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("scenery"),
                required_features: adapter.features() & wanted,
                memory_hints: memory_hints(),
                ..Default::default()
            }),
        )
        .ok()?;
        Some(Self {
            adapter,
            device,
            queue,
        })
    }
}

/// Has wgpu reserve memory in blocks that start at 8 MiB for the GPU and 4
/// for the CPU, and double up to its usual sizes as more is used.
///
/// Its default starts with 128 and 64, most of which a movie and its
/// controls leave unused.
fn memory_hints() -> wgpu::MemoryHints {
    wgpu::MemoryHints::Manual {
        suballocated_device_memory_block_size: (8 << 20)..(256 << 20),
    }
}

/// The driver's compiled pipelines for one adapter, loaded from disk and
/// written back after the first frame. Only Vulkan offers one; on other
/// backends this holds nothing.
#[derive(Debug, Default)]
pub(crate) struct PipelineCache {
    /// The cache, when the device supports one.
    cache: Option<wgpu::PipelineCache>,
    /// Where it's kept.
    path: Option<PathBuf>,
    /// The size of the data last read or written. The driver's data only
    /// grows when it compiles something new.
    stored: usize,
}

impl PipelineCache {
    /// The cache for `gpu`'s adapter, with what an earlier run stored.
    pub(crate) fn load(gpu: &Gpu) -> Self {
        if !gpu
            .device
            .features()
            .contains(wgpu::Features::PIPELINE_CACHE)
        {
            return Self::default();
        }
        let Some(path) = cache_path(&gpu.adapter) else {
            return Self::default();
        };
        let data = std::fs::read(&path).ok();
        // SAFETY: the data is absent, or what an earlier run wrote for an
        // adapter with the same vendor and device ids: the file is named
        // after them. wgpu checks the data's header against the adapter
        // and driver version first, and with `fallback` a blob the driver
        // rejects means an empty cache rather than an error.
        let cache = unsafe {
            gpu.device.create_pipeline_cache(
                &wgpu::PipelineCacheDescriptor {
                    label: Some("scenery pipelines"),
                    data: data.as_deref(),
                    fallback: true,
                },
            )
        };
        Self {
            cache: Some(cache),
            path: Some(path),
            stored: data.map_or(0, |data| data.len()),
        }
    }

    /// The cache to build pipelines with, if there is one.
    pub(crate) fn handle(&self) -> Option<wgpu::PipelineCache> {
        self.cache.clone()
    }

    /// What the cache held at startup, for the startup report.
    pub(crate) fn describe(&self) -> String {
        match (&self.cache, self.stored) {
            (None, _) => "no pipeline cache".to_owned(),
            (Some(_), 0) => "empty pipeline cache".to_owned(),
            (Some(_), size) => {
                format!("pipeline cache {} KiB", size / 1024)
            }
        }
    }

    /// Writes the cache to disk if it grew. The data goes to a temporary
    /// file that then replaces the old one, so another run reading it
    /// never sees half of it. A failed write is reported and otherwise
    /// ignored: the next run just compiles again.
    pub(crate) fn store(&mut self) {
        let (Some(cache), Some(path)) = (&self.cache, &self.path)
        else {
            return;
        };
        let Some(data) = cache.get_data() else {
            return;
        };
        if data.len() == self.stored {
            return;
        }
        let staged = path
            .with_extension(format!("{}.tmp", std::process::id()));
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&staged, &data))
            .and_then(|()| std::fs::rename(&staged, path));
        match written {
            Ok(()) => self.stored = data.len(),
            Err(error) => {
                let _ = std::fs::remove_file(&staged);
                eprintln!(
                    "couldn't save the pipeline cache to {}: {error}",
                    path.display()
                );
            }
        }
    }
}

/// Where `adapter`'s cache lives: a file named after it, in the
/// directory [`PIPELINE_CACHE_VARIABLE`] names or the user's cache
/// directory. `None` when the cache is turned off, no directory is known
/// or the adapter's backend keeps no cache.
fn cache_path(adapter: &wgpu::Adapter) -> Option<PathBuf> {
    let directory = match std::env::var_os(PIPELINE_CACHE_VARIABLE) {
        Some(named) if named == "off" => return None,
        Some(named) => PathBuf::from(named),
        None => {
            user_cache_directory()?.join("scenery").join("pipelines")
        }
    };
    let key = wgpu::util::pipeline_cache_key(&adapter.get_info())?;
    Some(directory.join(key))
}

/// The platform's per-user cache directory: `%LOCALAPPDATA%` on Windows,
/// otherwise `$XDG_CACHE_HOME` or `~/.cache`.
fn user_cache_directory() -> Option<PathBuf> {
    let env = |name| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        return env("LOCALAPPDATA");
    }
    env("XDG_CACHE_HOME")
        .or_else(|| env("HOME").map(|home| home.join(".cache")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_backends_this_build_has_are_tried() {
        if std::env::var_os("WGPU_BACKEND").is_some() {
            return;
        }
        let built = wgpu::Instance::enabled_backend_features();
        let tiers = backend_tiers();
        assert!(!tiers.is_empty());
        for tier in &tiers {
            assert!(
                !tier.is_empty() && built.contains(*tier),
                "{tier:?}"
            );
        }
    }
}
