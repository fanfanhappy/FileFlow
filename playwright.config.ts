import {existsSync} from 'node:fs';
import {defineConfig} from '@playwright/test';
const edgePath='C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
export default defineConfig({testDir:'./tests',use:{baseURL:'http://127.0.0.1:5173',viewport:{width:1380,height:810},...(existsSync(edgePath)?{launchOptions:{executablePath:edgePath}}:{})},webServer:{command:'npm run dev',url:'http://127.0.0.1:5173',reuseExistingServer:true}});
