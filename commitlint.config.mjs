/**
 * Regras de commit do FileRSK.
 *
 * Formato: `tipo(escopo): mensagem em pt-BR`
 * Exemplo: `feat(fila): adiciona retomada de upload`
 *
 * - tipo e escopo em inglês (padrão Conventional Commits)
 * - descrição em português, minúscula, sem ponto final
 * - cabeçalho (tipo+escopo+mensagem) com menos de 100 caracteres
 */
export default {
  extends: ['@commitlint/config-conventional'],
  rules: {
    // Cabeçalho inteiro abaixo de 100 caracteres.
    'header-max-length': [2, 'always', 99],
    // Descrição curta e sem ponto final.
    'subject-max-length': [2, 'always', 72],
    'subject-full-stop': [2, 'never', '.'],
    'subject-case': [2, 'always', 'lower-case'],
    // Escopo obrigatório e em minúsculas.
    'scope-empty': [2, 'never'],
    'scope-case': [2, 'always', 'lower-case'],
    'type-case': [2, 'always', 'lower-case'],
    'type-enum': [
      2,
      'always',
      [
        'feat',
        'fix',
        'perf',
        'refactor',
        'test',
        'docs',
        'build',
        'ci',
        'chore',
        'style',
        'revert',
      ],
    ],
  },
};
