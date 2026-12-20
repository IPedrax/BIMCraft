;; A plugin that reports its own error, as the SDK writes it: the call fails, but the host's failure journal isn't for it.
(module
  (memory (export "memory") 1)
  (data (i32.const 16) "{\"bimcraftError\":\"plugin said no\"}")
  (func (export "bimcraft_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 16) (i64.const 32)) (i64.const 34))))
