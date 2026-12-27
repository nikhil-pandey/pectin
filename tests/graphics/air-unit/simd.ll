; Exercise native subgroups and 32-lane tile groups with the same calls.
declare i16 @air.get_simdgroup_size.i16()
declare void @air.simdgroup.barrier(i32)
declare i1 @air.simd_is_first()
declare i1 @air.simd_any(i1)
declare i1 @air.simd_all(i1)
declare i64 @air.simd_ballot.i64(i1)
declare <2 x half> @air.simd_sum.v2f16(<2 x half>)
declare i16 @air.simd_prefix_inclusive_product.s.i16(i16)
declare float @air.simd_prefix_exclusive_min.f32(float)
declare i8 @air.simd_prefix_inclusive_max.s.i8(i8)
declare i32 @air.simd_prefix_exclusive_and.u.i32(i32)
declare i32 @air.simd_or.u.i32(i32)
declare i32 @air.simd_xor.u.i32(i32)
declare <2 x half> @air.simd_broadcast_first.v2f16(<2 x half>)
declare i32 @air.simd_broadcast.u.i32(i32, i16)
declare i16 @air.simd_shuffle.s.i16(i16, i16)
declare i16 @air.simd_shuffle_up.s.i16(i16, i16)
declare i16 @air.simd_shuffle_down.s.i16(i16, i16)
declare i16 @air.simd_shuffle_xor.s.i16(i16, i16)
declare <2 x half> @air.simd_shuffle_and_fill_up.v2f16(<2 x half>, <2 x half>, i16, i16)
declare i32 @air.simd_shuffle_and_fill_down.u.i32(i32, i32, i16, i16)
declare i32 @air.quad_min.u.i32(i32)
declare <2 x half> @air.quad_shuffle_down.v2f16(<2 x half>, i16)

define void @lanes(i1 %p, i8 %byte, i16 %short, i32 %word, float %x, <2 x half> %v, <2 x half> %fill) {
entry:
  %size = call i16 @air.get_simdgroup_size.i16()
  call void @air.simdgroup.barrier(i32 1)
  %first = call i1 @air.simd_is_first()
  %any = call i1 @air.simd_any(i1 %p)
  %all = call i1 @air.simd_all(i1 %p)
  %ballot = call i64 @air.simd_ballot.i64(i1 %p)
  %sum = call <2 x half> @air.simd_sum.v2f16(<2 x half> %v)
  %product = call i16 @air.simd_prefix_inclusive_product.s.i16(i16 %short)
  %min = call float @air.simd_prefix_exclusive_min.f32(float %x)
  %max = call i8 @air.simd_prefix_inclusive_max.s.i8(i8 %byte)
  %and = call i32 @air.simd_prefix_exclusive_and.u.i32(i32 %word)
  %or = call i32 @air.simd_or.u.i32(i32 %word)
  %xor = call i32 @air.simd_xor.u.i32(i32 %word)
  %read = call <2 x half> @air.simd_broadcast_first.v2f16(<2 x half> %sum)
  %broadcast = call i32 @air.simd_broadcast.u.i32(i32 %word, i16 %short)
  %shuffle = call i16 @air.simd_shuffle.s.i16(i16 %product, i16 %short)
  %up = call i16 @air.simd_shuffle_up.s.i16(i16 %short, i16 1)
  %down = call i16 @air.simd_shuffle_down.s.i16(i16 %short, i16 1)
  %flip = call i16 @air.simd_shuffle_xor.s.i16(i16 %short, i16 2)
  %filled = call <2 x half> @air.simd_shuffle_and_fill_up.v2f16(<2 x half> %sum, <2 x half> %fill, i16 %short, i16 8)
  %wrapped = call i32 @air.simd_shuffle_and_fill_down.u.i32(i32 %word, i32 %word, i16 %short, i16 16)
  %quad = call i32 @air.quad_min.u.i32(i32 %word)
  %rotated = call <2 x half> @air.quad_shuffle_down.v2f16(<2 x half> %v, i16 %short)
  br label %loop
loop:
  %local = add i16 %short, 1
  %scan = call i16 @air.simd_prefix_inclusive_product.s.i16(i16 %local)
  br i1 %p, label %loop, label %done
done:
  br i1 %p, label %divergent, label %exit
divergent:
  %conditional = add i32 %word, 1
  %partial = call i32 @air.simd_or.u.i32(i32 %conditional)
  call void @air.simdgroup.barrier(i32 1)
  br label %exit
exit:
  ret void
}
