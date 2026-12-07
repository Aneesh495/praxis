# Praxis Pure Nix Test Suite: NIST SHA-256 Cryptographic Hash

let
  lib = import ../../lib {};
  runner = import ./test_runner.nix;
  sha256 = lib.sha256;

in
runner.runSuite "sha256" [
  (runner.testCase "nist_empty_string_vector" (_:
    let
      hash = sha256.hashString "";
    in
    hash == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  ))

  (runner.testCase "nist_abc_vector" (_:
    let
      hash = sha256.hashString "abc";
    in
    hash == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  ))

  (runner.testCase "nist_56_byte_chunk_boundary_vector" (_:
    let
      hash = sha256.hashString "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    in
    hash == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
  ))

  # hashString takes the builtins.hashString branch whenever the evaluator has
  # it, so these call the pure Nix implementation directly.
  (runner.testCase "pure_hash_bytes_nist_vectors" (_:
    sha256.hashBytes [ ] == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855" &&
    sha256.hashBytes [ 97 98 99 ] == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  ))

  (runner.testCase "pure_hash_bytes_full_block" (_:
    # 64 bytes "abc...zabc...l": padding spills into a second block
    sha256.hashBytes (builtins.genList (i: 97 + i - (i / 26) * 26) 64)
      == "2fcd5a0d60e4c941381fcc4e00a4bf8be422c3ddfafb93c809e8d1e2bfffae8e"
  ))

  (runner.testCase "pure_hash_bytes_multi_block" (_:
    # bytes 0..255 twice (512 bytes, 9 blocks after padding)
    sha256.hashBytes (builtins.genList (i: i - (i / 256) * 256) 512)
      == "110009dcee21620b166f3abfecb5eff7a873be729d1c2d53822e7acc5f34eb9b"
  ))
]
