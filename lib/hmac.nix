# Praxis Pure Nix Standard Library
# RFC 2104 / FIPS 198-1 HMAC-SHA256 Authentication Engine
#
# Implements Keyed-Hash Message Authentication Code (HMAC) using SHA-256 in pure Nix.
# Used for cryptographic tokens, WireGuard handshake derivations, and webhook signatures.

let
  sha256 = import ./sha256.nix;
  hex = import ./hex.nix;
  bitset = import ./bitset.nix;

  blockSize = 64; # 64 bytes block size for SHA-256
  ipadByte = 54;  # 0x36
  opadByte = 92;  # 0x5c

in
rec {
  # Computes HMAC-SHA256 over byte lists (integers 0-255).
  # Returns: 64-character lowercase hexadecimal MAC string
  hmacSha256Bytes = keyBytes: msgBytes:
    let
      # Keys longer than the block size are hashed first (RFC 2104 section 2)
      shortKey =
        if builtins.length keyBytes > blockSize then
          hex.hexToBytes (sha256.hashBytes keyBytes)
        else
          keyBytes;
      paddedKey = shortKey ++ builtins.genList (_: 0) (blockSize - builtins.length shortKey);

      kIpad = builtins.map (k: bitset.xor32 k ipadByte) paddedKey;
      kOpad = builtins.map (k: bitset.xor32 k opadByte) paddedKey;

      # Inner hash: H(K_ipad || message)
      innerHashBytes = hex.hexToBytes (sha256.hashBytes (kIpad ++ msgBytes));
    in
    # Outer hash: H(K_opad || inner_hash)
    sha256.hashBytes (kOpad ++ innerHashBytes);

  # Computes HMAC-SHA256 over a message using a key, both ASCII strings.
  # Returns: 64-character lowercase hexadecimal MAC string
  hmacSha256 = keyStr: msgStr:
    hmacSha256Bytes (sha256.stringToBytes keyStr) (sha256.stringToBytes msgStr);
}
