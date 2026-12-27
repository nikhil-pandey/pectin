target datalayout = "e-p:64:64:64"
@constant = internal addrspace(2) constant [2 x i32] [i32 7, i32 34]
@shared = internal addrspace(3) global i32 0
define ptr @loop(i1 %cond, ptr %base, ptr %other) {
entry:
  br label %loop
loop:
  %cyclic = phi ptr [ %base, %entry ], [ %tail, %loop ]
  %missing = phi ptr [ null, %entry ], [ %missing, %loop ]
  %undef = phi ptr [ undef, %entry ], [ poison, %loop ]
  %both = select i1 %cond, ptr %cyclic, ptr %other
  %maybe = select i1 %cond, ptr %both, ptr null
  %tail = getelementptr i8, ptr %maybe, i64 2
  %from_load = load ptr, ptr %base
  %global = addrspacecast ptr addrspace(2) @constant to ptr
  %scratch = addrspacecast ptr addrspace(3) @shared to ptr
  %properties = select i1 %cond, ptr %global, ptr %scratch
  %constant_expr = select i1 %cond, ptr addrspace(2) getelementptr ([2 x i32], ptr addrspace(2) @constant, i64 0, i64 1), ptr addrspace(2) null
  br i1 %cond, label %loop, label %done
done:
  ret ptr %cyclic
}
