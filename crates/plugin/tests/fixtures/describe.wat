(module
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"description\":\"From describe\",\"author\":\"BIMCraft\",\"icon\":\"script\",\"settings\":null,\"panels\":[],\"functions\":[{\"id\":\"hello\",\"label\":\"Hello\"}]}")
  (func (export "bimcraft_alloc") (param i32) (result i32) i32.const 2048)
  (func (export "bimcraft_run") (param i32 i32 i32 i32) (result i64) i64.const 4398046511244)
)
