; Implicit tile access, explicit per-pixel shared addresses and deferred slice stores.
declare i16 @air.get_imageblock_width()
declare i32 @air.get_imageblock_height()
declare ptr addrspace(3) @air.imageblock_data(<2 x i16>, i32, i16)
declare <2 x half> @air.load.implicit_imageblock.v2f16(i32, <2 x i16>, i32, i16)
declare <4 x float> @air.load.implicit_imageblock.v4f32(i32, <2 x i32>, i32, i16)
declare void @air.store.implicit_imageblock.v2f16(<2 x half>, i32, <2 x i16>, i32, i16)
declare void @air.store.implicit_imageblock.v4f32(<4 x float>, i32, <2 x i32>, i32, i16)
declare void @air.write_imageblock_slice_to_texture_2d.v2i16.v2f16(
    ptr addrspace(1), ptr addrspace(3), i1, <2 x i16>, <2 x i16>, <2 x i16>, i16, i1, i32)
declare void @"air.write_imageblock_slice_to_texture_2d.v2i16.v\0B2f16"(
    ptr addrspace(1), ptr addrspace(3), i1, <2 x i16>, <2 x i16>, <2 x i16>, i16, i1, i32)
declare void @air.write_imageblock_slice_to_texture_2d.v2i32.i32(
    ptr addrspace(1), ptr addrspace(3), i1, <2 x i32>, <2 x i32>, <2 x i32>, i32, i1, i32)

define void @tile(<2 x i16> %xy, <2 x i32> %wide) {
  %a = call <2 x half> @air.load.implicit_imageblock.v2f16(i32 0, <2 x i16> %xy, i32 0, i16 0)
  %b = call <4 x float> @air.load.implicit_imageblock.v4f32(i32 8, <2 x i32> %wide, i32 0, i16 0)
  call void @air.store.implicit_imageblock.v2f16(<2 x half> %a, i32 0, <2 x i16> %xy, i32 0, i16 0)
  call void @air.store.implicit_imageblock.v4f32(<4 x float> %b, i32 8, <2 x i32> %wide, i32 0, i16 0)
  ret void
}

define void @explicit(ptr addrspace(1) %texture, <2 x i16> %xy, <2 x i32> %wide) {
  %width = call i16 @air.get_imageblock_width()
  %height = call i32 @air.get_imageblock_height()
  %base = call ptr addrspace(3) @air.imageblock_data(<2 x i16> zeroinitializer, i32 0, i16 0)
  %pixel = call ptr addrspace(3) @air.imageblock_data(<2 x i16> %xy, i32 0, i16 0)
  call void @air.write_imageblock_slice_to_texture_2d.v2i16.v2f16(
      ptr addrspace(1) %texture, ptr addrspace(3) %base, i1 true, <2 x i16> %xy,
      <2 x i16> <i16 16, i16 8>, <2 x i16> %xy, i16 0, i1 false, i32 0)
  call void @"air.write_imageblock_slice_to_texture_2d.v2i16.v\0B2f16"(
      ptr addrspace(1) %texture, ptr addrspace(3) %base, i1 true, <2 x i16> %xy,
      <2 x i16> <i16 16, i16 8>, <2 x i16> %xy, i16 0, i1 false, i32 0)
  call void @air.write_imageblock_slice_to_texture_2d.v2i32.i32(
      ptr addrspace(1) %texture, ptr addrspace(3) %pixel, i1 true, <2 x i32> %wide,
      <2 x i32> undef, <2 x i32> %wide, i32 1, i1 false, i32 0)
  ret void
}

; A deferred store requires a scalar mip level.
declare void @air.write_imageblock_slice_to_texture_2d.bad_lod.v2f16(ptr addrspace(1), ptr addrspace(3), i1, <2 x i16>, <2 x i16>, <2 x i16>, <2 x i16>)
define void @vector_lod(ptr addrspace(1) %a0, ptr addrspace(3) %a1, <2 x i16> %a3, <2 x i16> %a4, <2 x i16> %a5, <2 x i16> %a6) {
  call void @air.write_imageblock_slice_to_texture_2d.bad_lod.v2f16(ptr addrspace(1) %a0, ptr addrspace(3) %a1, i1 true, <2 x i16> %a3, <2 x i16> %a4, <2 x i16> %a5, <2 x i16> %a6)
  ret void
}
