(module
  (import "bimcraft" "file_exists" (func $call (param i32 i32) (result i64)))
  (memory (export "memory") 512)
  (func (export "bimcraft_alloc") (param i32) (result i32) (i32.const 16384))
  (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64)
    (call $call (local.get 2) (local.get 3))))
