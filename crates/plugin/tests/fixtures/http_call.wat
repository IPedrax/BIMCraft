(module
  (import "bimcraft" "http" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 16)
  (data (i32.const 1024) "{\"method\":\"POST\",\"url\":\"https://api.billing.example.org/v1/license\",\"headers\":{\"content-type\":\"application/json\"},\"body\":\"{}\"}")
  (func (export "bimcraft_alloc") (param i32) (result i32) (i32.const 4096))
  (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64)
    (call $http (i32.const 1024) (i32.const 126))))
