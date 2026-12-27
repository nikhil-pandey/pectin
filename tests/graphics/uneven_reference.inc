static bool
cf_has_uneven_loop(struct exec_list *list)   /* (nir_has_divergent_loop looks at the outermost level only) */
{
   foreach_list_typed(nir_cf_node, node, node, list) {
      if (node->type == nir_cf_node_loop) {
         nir_loop *l = nir_cf_node_as_loop(node);
         if (l->divergent_break || cf_has_uneven_loop(&l->body))
            return true;
      } else if (node->type == nir_cf_node_if) {
         nir_if *f = nir_cf_node_as_if(node);
         if (cf_has_uneven_loop(&f->then_list) || cf_has_uneven_loop(&f->else_list))
            return true;
      }
   }
   return false;
}

static bool
reference_cs_has_uneven_loop(const nir_shader *tmpl)
{
   nir_shader *c = nir_shader_clone(NULL, tmpl);
   NIR_PASS(_, c, nir_lower_vars_to_ssa);
   bool progress;
   do {
      progress = false;
      NIR_PASS(progress, c, nir_opt_copy_prop);
      NIR_PASS(progress, c, nir_opt_remove_phis);
      NIR_PASS(progress, c, nir_opt_constant_folding);
      NIR_PASS(progress, c, nir_opt_dead_cf);
      NIR_PASS(progress, c, nir_opt_dce);
   } while (progress);
   nir_convert_to_lcssa(c, true, true);
   nir_divergence_analysis(c);
   bool yes = false;
   nir_foreach_function_impl(impl, c)
      yes = yes || cf_has_uneven_loop(&impl->body);
   ralloc_free(c);
   return yes;
}
