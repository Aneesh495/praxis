# Praxis Pure Nix Test Suite: Cgroup v2 Resource Limits

let
  lib = import ../../lib {};
  runner = import ./test_runner.nix;
  cgroup = lib.cgroup;

in
runner.runSuite "cgroup" [
  (runner.testCase "default_limits_drop_empty_cpu_quota" (_:
    cgroup.toSystemdResourceLimits {} == [
      "CPUWeight=100"
      "TasksMax=4096"
      "MemorySwapMax=0"
      "IOWeight=100"
    ]
  ))

  (runner.testCase "explicit_limits_render_systemd_directives" (_:
    let
      res = cgroup.toSystemdResourceLimits {
        cpuMaxQuota = 50000;
        memoryHighBytes = 1073741824;
        memoryMaxBytes = 2147483648;
        pidsMax = 512;
      };
    in
    builtins.elem "CPUQuota=50%" res &&
    builtins.elem "MemoryHigh=1073741824" res &&
    builtins.elem "MemoryMax=2147483648" res &&
    builtins.elem "TasksMax=512" res
  ))

  (runner.testCase "cgroup_v2_files_default_to_max" (_:
    let
      files = cgroup.toCgroupV2Files {};
    in
    files."cpu.max" == "max 100000" &&
    files."memory.max" == "max" &&
    files."memory.high" == "max"
  ))
]
