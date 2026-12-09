# shellcheck shell=bash
# Whether this host must run the GPU tests (FND-419). Sourced by check-all.sh and
# by its self-test, scripts/test-gpu-host.py, so the test runs the code that sets
# the variable.
#
# The gate used to require a GPU only where `nvidia-smi -L` listed one, so on an
# AMD host the requirement was never set and each GPU test decided for itself,
# from its own wgpu probe, whether to run or skip: a run in which the probe saw
# no adapter skipped and passed, having run nothing (FND-163's class). The
# requirement is not taken from that probe, because the run it misses is the one
# that must fail.
#
# gpu_host_decide DRM_DIR — DRM_DIR is /sys/class/drm on a real host. Sets and
# exports FNEC_GPU_REQUIRED=1 where a GPU is required, leaves it unset where not,
# and leaves a preset value (even `0` or empty) alone. GPU_HOST_REASON says which
# rule decided, for the gate's output. Uses shell builtins only, apart from
# nvidia-smi.

# Drivers the GPU suite has passed on. A driver joins once a host with it passes
# the gate with FNEC_GPU_REQUIRED=1: radeon has no Vulkan driver, nouveau and
# older i915 parts have none or a partial one, so listing them would fail hosts
# whose GPU wgpu cannot use.
GPU_HOST_DRIVERS=(amdgpu nvidia)

# Display drivers of virtual machines and software devices: present on CI
# runners and VMs, never a GPU the suite can use. Only used to keep the notice
# below quiet; the list above is what decides.
GPU_HOST_VIRTUAL=(virtio_gpu virtio-gpu hyperv_drm bochs bochs-drm simpledrm simplefb vmwgfx qxl cirrus cirrus-qemu vkms vgem efifb)

gpu_host_decide() {
    local drm="$1" card name drv d
    local -a others=()
    if [[ -n "${FNEC_GPU_REQUIRED+set}" ]]; then
        GPU_HOST_REASON="preset FNEC_GPU_REQUIRED=${FNEC_GPU_REQUIRED}"
        export FNEC_GPU_REQUIRED
        return 0
    fi
    # A `while` that reads nothing exits 0, so the loop's subshell ends on 1.
    if command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi -L 2>/dev/null | (
        while IFS= read -r line; do
            [[ "$line" == "GPU "* ]] && exit 0
        done
        exit 1
    ); then
        export FNEC_GPU_REQUIRED=1
        GPU_HOST_REASON="nvidia-smi lists a GPU"
        return 0
    fi
    for card in "$drm"/card*; do
        name="${card##*/}"
        # card1-DP-1 and the like are connectors of card1, not devices.
        [[ "$name" =~ ^card[0-9]+$ ]] || continue
        drv="$(cd -P "$card/device/driver" 2>/dev/null && pwd)" || continue
        drv="${drv##*/}"
        for d in "${GPU_HOST_DRIVERS[@]}"; do
            if [[ "$drv" == "$d" ]]; then
                export FNEC_GPU_REQUIRED=1
                GPU_HOST_REASON="$drv, $name"
                return 0
            fi
        done
        for d in "${GPU_HOST_VIRTUAL[@]}"; do
            [[ "$drv" == "$d" ]] && continue 2
        done
        others+=("$drv ($name)")
    done
    GPU_HOST_REASON="no listed driver"
    if [[ ${#others[@]} -gt 0 ]]; then
        GPU_HOST_REASON+="; ${others[*]} present but not in the required list, so GPU tests may skip"
    fi
    return 0
}
