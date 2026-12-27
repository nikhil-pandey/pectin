; Compare call dispatch before and after normalizing AIR math prefixes.
declare float @air.sincos.f32(float, ptr)
declare <2 x half> @air.fast_sincos.v2f16(<2 x half>, ptr)
declare float @air.modf.f32(float, ptr)
declare <2 x half> @air.fast_modf.v2f16(<2 x half>, ptr)
declare float @air.lgamma_r.f32(float, ptr)
declare float @air.remquo.f32(float, float, ptr)
declare float @air.sin.f32(float)
declare float @air.fast_sin.f32(float)
declare float @air.native_sin.f32(float)
declare <2 x half> @air.half_cos.v2f16(<2 x half>)
declare float @air.atan2.f32(float, float)
declare float @air.fast_sqrt.f32(float)
declare float @air.sqrt.f32(float)
declare i1 @llvm.is.fpclass.f32(float, i32 immarg)
declare i64 @air.reverse_bits.u.i64(i64)
declare i16 @air.get_simdgroup_size.i16()
declare float @air.simd_sum.f32(float)
declare void @air.simdgroup.barrier(i32)
declare void @air.fast_discard_fragment()
declare i32 @air.native_unknown.i32(i32)
declare float @external_function(float)

define void @arithmetic_cases(float %x, float %y, <2 x half> %v, i64 %wide, ptr %out, i1 %p) {
entry:
  %sin = call float @air.sincos.f32(float %x, ptr %out)
  %fast = call <2 x half> @air.fast_sincos.v2f16(<2 x half> %v, ptr %out)
  %frac = call float @air.modf.f32(float %x, ptr %out)
  %fracv = call <2 x half> @air.fast_modf.v2f16(<2 x half> %v, ptr %out)
  %gamma = call float @air.lgamma_r.f32(float %x, ptr %out)
  %rem = call float @air.remquo.f32(float %x, float %y, ptr %out)
  %normal = call float @air.sin.f32(float %x)
  %approx = call float @air.fast_sin.f32(float %x)
  %native = call float @air.native_sin.f32(float %x)
  %half = call <2 x half> @air.half_cos.v2f16(<2 x half> %v)
  %angle = call float @air.atan2.f32(float %x, float %y)
  %root = call float @air.fast_sqrt.f32(float %x)
  %plain = call float @air.fast_sqrt.f32(float %y)
  %exact = call float @air.sqrt.f32(float %x)
  %cmp = fcmp olt float %root, %exact
  %nan = call i1 @llvm.is.fpclass.f32(float %x, i32 3)
  %finite = call i1 @llvm.is.fpclass.f32(float %x, i32 504)
  %reverse = call i64 @air.reverse_bits.u.i64(i64 %wide)
  %lanes = call i16 @air.get_simdgroup_size.i16()
  %sum = call float @air.simd_sum.f32(float %x)
  call void @air.simdgroup.barrier(i32 1)
  call void @air.fast_discard_fragment()
  %unsupported = call i32 @air.native_unknown.i32(i32 0)
  %external = call float @external_function(float %x)
  br i1 %p, label %partial, label %done
partial:
  %local = fadd float %x, %y
  %conditional = call float @air.simd_sum.f32(float %local)
  call void @air.simdgroup.barrier(i32 1)
  br label %done
done:
  ret void
}
