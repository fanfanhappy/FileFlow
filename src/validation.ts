export const PROFILE_NAME_BYTES=150;
export function profileNameBytes(value:string){return new TextEncoder().encode(value).length;}
export function profileNameError(value:string){
 if(!value.trim())return '方案名称不能为空';
 if(profileNameBytes(value)>PROFILE_NAME_BYTES)return '方案名称超过长度上限（最多150字节，通常为50个汉字）';
 return '';
}
