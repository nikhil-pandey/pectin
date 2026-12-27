/* A private array read or written at a run-time index in the list? */
static bool
list_indexes_private_array(struct exec_list *list)
{
   foreach_list_typed(nir_cf_node, node, node, list) {
      if (node->type == nir_cf_node_block) {
         nir_foreach_instr(instr, nir_cf_node_as_block(node)) {
            if (instr->type != nir_instr_type_deref)
               continue;
            nir_deref_instr *d = nir_instr_as_deref(instr);
            if (d->deref_type == nir_deref_type_array && nir_deref_mode_is(d, nir_var_function_temp) &&
                !nir_src_is_const(d->arr.index))
               return true;
         }
      } else if (node->type == nir_cf_node_if) {
         nir_if *nif = nir_cf_node_as_if(node);
         if (list_indexes_private_array(&nif->then_list) || list_indexes_private_array(&nif->else_list))
            return true;
      } else if (node->type == nir_cf_node_loop) {
         if (list_indexes_private_array(&nir_cf_node_as_loop(node)->body))
            return true;
      }
   }
   return false;
}

static bool
list_has_loop(struct exec_list *list)
{
   foreach_list_typed(nir_cf_node, node, node, list) {
      if (node->type == nir_cf_node_loop)
         return true;
      if (node->type == nir_cf_node_if) {
         nir_if *nif = nir_cf_node_as_if(node);
         if (list_has_loop(&nif->then_list) || list_has_loop(&nif->else_list))
            return true;
      }
   }
   return false;
}

/* Only the innermost loops that index a private array may be unrolled; true if there is one. */
static bool
mark_loops(struct exec_list *list, bool reset)
{
   bool any = false;
   foreach_list_typed(nir_cf_node, node, node, list) {
      if (node->type == nir_cf_node_if) {
         nir_if *nif = nir_cf_node_as_if(node);
         any |= mark_loops(&nif->then_list, reset);
         any |= mark_loops(&nif->else_list, reset);
      } else if (node->type == nir_cf_node_loop) {
         nir_loop *loop = nir_cf_node_as_loop(node);
         const bool yes = !list_has_loop(&loop->body) && list_indexes_private_array(&loop->body);
         loop->control = yes || reset ? nir_loop_control_none : nir_loop_control_dont_unroll;
         any |= yes;
         any |= mark_loops(&loop->body, reset);
      }
   }
   return any;
}

/* "for (i = 0; i < 8; i++) acc[i] += ..." - the shape of MetalPerformanceShaders' matrix kernels.
 * Without unrolling every acc[i] becomes a tree of branches over the whole array (MatrixMultiplyNN: 6,700
 * QPU instructions with spills); unrolled, the indices are constants and the array is plain values. */
static void
unroll_private_array_loops(nir_shader *s)
{
   nir_function_impl *impl = nir_shader_get_entrypoint(s);
   if (!list_has_loop(&impl->body) || !list_indexes_private_array(&impl->body))
      return;
   const nir_shader_compiler_options *const own = s->options;
   nir_shader_compiler_options more = *own;
   more.max_unroll_iterations = 64;
   s->options = &more;
   for (unsigned round = 0; round < 8; round++) {
      bool progress = false;
      NIR_PASS(_, s, nir_lower_vars_to_ssa);
      NIR_PASS(_, s, nir_lower_alu_to_scalar, NULL, NULL);
      NIR_PASS(_, s, nir_opt_copy_prop);
      NIR_PASS(_, s, nir_opt_constant_folding);
      NIR_PASS(_, s, nir_opt_algebraic);
      NIR_PASS(_, s, nir_opt_constant_folding);
      NIR_PASS(_, s, nir_opt_cse);
      NIR_PASS(_, s, nir_opt_dce);
      if (!mark_loops(&impl->body, false))
         break;
      NIR_PASS(progress, s, nir_opt_loop_unroll);
      if (!progress)
         break;
   }
   mark_loops(&impl->body, true);
   s->options = own;
}
