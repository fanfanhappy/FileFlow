import {defineConfig} from 'vite';
export default defineConfig({clearScreen:false,server:{port:5173,strictPort:true,watch:{ignored:['**/src-tauri/**','**/native/**/target/**','**/releases/**','**/work/**','**/test-results/**','**/playwright-report/**','**/*.exe','**/*.dll','**/*.zip','**/*.msix']}}});
