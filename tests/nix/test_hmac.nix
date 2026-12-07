# Praxis Pure Nix Test Suite: RFC 4231 HMAC-SHA256 Message Authentication

let
  lib = import ../../lib {};
  runner = import ./test_runner.nix;
  hmac = lib.hmac;
  repeat = n: b: builtins.genList (_: b) n;

in
runner.runSuite "hmac" [
  (runner.testCase "rfc4231_test_case_1" (_:
    # Key: 20 bytes of 0x0b, Data: "Hi There"
    hmac.hmacSha256Bytes (repeat 20 11) (lib.sha256.stringToBytes "Hi There")
      == "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
  ))

  (runner.testCase "rfc4231_test_case_2" (_:
    # Key: "Jefe", Data: "what do ya want for nothing?"
    hmac.hmacSha256 "Jefe" "what do ya want for nothing?"
      == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
  ))

  (runner.testCase "rfc4231_test_case_6_key_longer_than_block" (_:
    # Key: 131 bytes of 0xaa (hashed first), Data: test case 6 string
    hmac.hmacSha256Bytes (repeat 131 170)
      (lib.sha256.stringToBytes "Test Using Larger Than Block-Size Key - Hash Key First")
      == "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
  ))

  (runner.testCase "hmac_deterministic_output" (_:
    let
      res1 = hmac.hmacSha256 "k1" "payload";
      res2 = hmac.hmacSha256 "k1" "payload";
      resDiff = hmac.hmacSha256 "k2" "payload";
    in
    res1 == res2 && res1 != resDiff
  ))
]
