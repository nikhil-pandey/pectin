; Exercise AIR function constant encodings, static-init casts and predicates.
@enabled = externally_initialized constant i1 undef
@small = externally_initialized constant i13 undef
@wide = externally_initialized constant i64 undef
@halves = externally_initialized constant <8 x half> undef
@floats = externally_initialized constant [4 x float] undef
@bytes = externally_initialized constant <16 x i8> undef
@value = externally_initialized constant float undef
@pred = internal global i8 0
@missing = external global i8
@unsupported = constant double 0.0
@oversized = externally_initialized constant [4294967297 x i8] undef
@wide_attribute = constant i128 18446744073709551619
@llvm.global_ctors = appending global [1 x { i32, ptr, ptr }] [{ i32, ptr, ptr } { i32 65535, ptr @init, ptr null }]

declare i1 @air.is_function_constant_defined(ptr)
declare i8 @air.normalize_function_constant_predicate.i8(i8)
declare bfloat @air.convert.f.bf16.f.f16(half)
declare ppc_fp128 @air.convert.f.ppc.f.fp128(fp128)
declare float @air.convert.f.f32.s.i13(i13)
declare float @air.convert.f.f32.u.i13(i13)
declare half @air.convert.f.f16.f.f32(float)
declare i32 @air.convert.s.i32.f.f32(float)
declare i32 @air.convert.u.i32.f.f32(float)
declare i64 @air.convert.s.i64.s.i32(i32)
declare i64 @air.convert.s.i64.u.i32(i32)
declare i32 @air.convert.s.i32.u.i32(i32)

define internal void @init() section "air.static_init" {
  ; Repeated uses of a single instruction must only cause one deletion.
  %set = call i1 @air.is_function_constant_defined(ptr @enabled) [ "deopt"(ptr @enabled) ]
  %v = load i1, ptr @enabled
  %both = and i1 %set, %v
  %b = zext i1 %both to i8
  %n = call i8 @air.normalize_function_constant_predicate.i8(i8 %b)
      [ "deopt"(ptr @air.normalize_function_constant_predicate.i8) ]
  store i8 %n, ptr @pred
  %x = load i13, ptr @small
  %s = call float @air.convert.f.f32.s.i13(i13 %x)
  %u = call float @air.convert.f.f32.u.i13(i13 %x)
  %half = call half @air.convert.f.f16.f.f32(float %s)
  ; These cannot be expressed with LLVM FPExt or FPTrunc.
  %bf = call bfloat @air.convert.f.bf16.f.f16(half %half)
  %ppc = call ppc_fp128 @air.convert.f.ppc.f.fp128(fp128 undef)
  %signed = call i32 @air.convert.s.i32.f.f32(float %s)
  %unsigned = call i32 @air.convert.u.i32.f.f32(float %u)
  %sext = call i64 @air.convert.s.i64.s.i32(i32 %signed)
  %zext = call i64 @air.convert.s.i64.u.i32(i32 %unsigned)
  ret void
dead:
  ; LLVM permits a self-referential operand in an unreachable block.
  %identity = call i32 @air.convert.s.i32.u.i32(i32 %identity)
  unreachable
}

; Conversions outside the constructor stay intact.
define float @keep_cast(i13 %x) {
  %v = call float @air.convert.f.f32.u.i13(i13 %x)
  ret float %v
}

!air.function_constants = !{!0, !1, !2, !3, !4, !5, !6}
!0 = !{ptr @enabled, !"bool", !"enabled", i32 0}
!1 = !{ptr @small, !"short", !"small", i32 1}
!2 = !{ptr @wide, !"long", !"wide", i32 63}
!3 = !{ptr @halves, !"half8", !"halves", i32 64}
!4 = !{ptr @floats, !"float4", !"floats", i32 65}
!5 = !{ptr @bytes, !"char16", !"bytes", i32 85}
!6 = !{ptr @value, !"float", !"value", i32 127}

!test.predicates = !{!7, !8, !9, !17, !19, !20}
!7 = !{!"air.function_constant", !10, !"air.render_target", i32 0}
!8 = !{i32 2, !"air.function_constant", !11, !"air.buffer"}
!9 = !{!"air.function_constant", !12, !"air.render_target", i32 1}
!10 = !{ptr @enabled}
!11 = !{ptr @pred}
!12 = !{ptr @missing}

; Each error case is appended to a fresh copy of the declaration list.
!test.invalid = !{!13, !14, !15, !16, !18}
!13 = !{ptr @small}
!14 = !{ptr @small, !"short", !"small", i32 -1}
!15 = !{ptr @small, !"short", !"small", i32 128}
!16 = !{ptr @unsupported, !"double", !"unsupported", i32 13}
!17 = !{!"air.render_target", ptr @pred, ptr @small, ptr @missing, i32 -1, ptr @enabled, ptr @wide_attribute}
!18 = !{ptr @oversized, !"array", !"oversized", i32 14}
!19 = !{!"air.function_constant", null, !"air.render_target", i32 0}
!20 = !{i32 1, !"air.function_constant", !"wrong", !"air.buffer"}
