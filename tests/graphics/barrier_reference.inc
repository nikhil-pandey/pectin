static bool
cf_list_has_wg_barrier(struct exec_list *list, bool *in_loop, bool inside_loop, bool *if_bad_jump)
{
   bool found = false;
   foreach_list_typed(nir_cf_node, node, node, list) {
      switch (node->type) {
      case nir_cf_node_block: {
         nir_block *b = nir_cf_node_as_block(node);
         nir_foreach_instr(instr, b) {
            if (instr->type != nir_instr_type_intrinsic)
               continue;
            nir_intrinsic_instr *in = nir_instr_as_intrinsic(instr);
            const bool is_bar = in->intrinsic == nir_intrinsic_barrier &&
                                nir_intrinsic_execution_scope(in) != SCOPE_NONE;
            if (is_bar || is_parallel_ib_flush(instr)) {
               found = true;
               if (inside_loop && in_loop)
                  *in_loop = true;
            }
         }
         break;
      }
      case nir_cf_node_if: {
         nir_if *nif = nir_cf_node_as_if(node);
         bool tb = cf_list_has_wg_barrier(&nif->then_list, in_loop, inside_loop, if_bad_jump);
         bool eb = cf_list_has_wg_barrier(&nif->else_list, in_loop, inside_loop, if_bad_jump);
         if (tb || eb) {
            found = true;
            if (if_bad_jump) {
               nir_block *tl = nir_if_last_then_block(nif);
               nir_block *el = nir_if_last_else_block(nif);
               if (nir_block_ends_in_jump(tl) || nir_block_ends_in_jump(el))
                  *if_bad_jump = true;
            }
         }
         break;
      }
      case nir_cf_node_loop: {
         nir_loop *loop = nir_cf_node_as_loop(node);
         if (cf_list_has_wg_barrier(&loop->body, in_loop, true, if_bad_jump))
            found = true;
         break;
      }
      default:
         break;
      }
   }
   return found;
}
