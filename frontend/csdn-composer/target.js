// The offline browser recipe builds a separate ID and replaces this file in a
// temporary directory. The owner extension has no fixture setting.
export const synthetic = false
export const origin = 'https://editor.csdn.net'
export const destination = 'https://editor.csdn.net/md/'
export const host = 'ai.onsager.kirzner_csdn'
export const permission = { origins: [origin + '/*'] }
