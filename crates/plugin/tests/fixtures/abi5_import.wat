(module
  (import "bimcraft" "http" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (func (export "bimcraft_alloc") (param i32) (result i32) (i32.const 4096))
  (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64) (i64.const 0)))
