# VITian-AP Complete API & Client Implementation Guide (Non-Payment)

Single self-contained specification for building a custom client/UI for **VITian-AP** (`edu.vitap.vtopap.androidapp` v2.0.0, `versionCode` 5).  
All details were extracted statically from the arm64 Dart 3.10.1 AOT snapshot (`libapp.so`) and **49 of 77 non-payment operations** were verified live against `https://mobileapp.vitap.ac.in/`. The 9 payment/wallet/receipt endpoints are intentionally excluded.

> **Verification Legend**
> - **Live-verified**: Request and decrypted HTTP 200 response confirmed directly against the live API.
> - **Static-verified**: Extracted from `libapp.so` request builders and Dart `fromJson` parsers (mutating endpoints or empty-state paths not invoked live).

---

## 1. Server Identity & Base URLs

| Property | Value |
|---|---|
| Package / Version | `edu.vitap.vtopap.androidapp` v2.0.0 (`versionCode` 5) |
| API Origin | `https://mobileapp.vitap.ac.in/` |
| Pre-Auth Login/OTP Endpoint | `POST https://mobileapp.vitap.ac.in/login/vitian/appLogin` |
| Live Signed-In `urlPath` | `api/vitian/` (returned dynamically by `submitOtp`) |
| Signed-In Endpoint Pattern | `POST https://mobileapp.vitap.ac.in/{urlPath}{operationName}` |
| HTTP Method | **`POST`** for every endpoint |
| Response Content | HTTP 200 returns raw **Base64 AES-128-CBC ciphertext** (`text/plain`), which decrypts to UTF-8 JSON |
| TLS Cert Pin (Android app) | `11C37FCBD12B6C302D19D598BE224EBAE2E43A2AD25D09C2F1181F664E529DD6` (standard HTTPS works normally for custom clients) |

---

## 2. Cryptography, Headers & Transport Modes

### 2.1 AES-128-CBC-PKCS7 (Base64)

- **Algorithm:** `AES-128-CBC` with `PKCS7` padding, Base64-encoded UTF-8 string.
- **Key (16 ASCII bytes):** `Da&%TbyFUC5Ku6wr`
- **IV (16 ASCII bytes):** `P2x4y@9bJCm9vD8Z`
- **Used for:**
  1. **Decrypting every HTTP 200 response body** from all endpoints.
  2. **Encrypting request payloads** ONLY for `appLogin` (in JSON body) and `setMpin` / `validateMpin` (in HTTP header).
  3. Encrypting cached rows in the official app's local SQLite `VitianLocalDB`.

### 2.2 RSA-1024 PKCS#1 v1.5 (Base64)

- **Algorithm:** `RSA` with `PKCS1v15` padding, Base64-encoded output.
- **Public Key (X.509 SPKI PEM, embedded in `libapp.so` `_kDartIsolateSnapshotData` at `0x4ca78`):**
  ```pem
  -----BEGIN PUBLIC KEY-----
  MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCtM/kdbTfVBW0DGYZT8SQ3Wew5
  my77YwwG+M3hmwsePC/gId61YrxeQC15bqCZhglMTWe6oCd7L3E1E59nlSPKrXyL
  xr1s8kiY7PPVafSnR+b0c7yfFj9ZZsbD/FWA8uzAd/mFGZ8PBJrSdo8ahkD3qI2K
  eUpJnv5FDvN4QMp/kQIDAQAB
  -----END PUBLIC KEY-----
  ```
- **Used for:**
  1. `S-KEY-USER` header on every request.
  2. `userEnc` field on password sign-in (`rsaEncrypt(f"{username}:{password}")`).

### 2.3 Request Headers (Every Request)

| Header | Value |
|---|---|
| `content-type` | `application/json; charset=UTF-8` (or `multipart/form-data` for Mode D uploads) |
| `S-API-KEY` | `""` before `submitOtp` succeeds; afterwards, the `data` token string returned by `submitOtp` |
| `S-KEY-USER` | `rsaEncrypt("{utcTimestamp}\|{regNoOrNull}\|vitian")` |

- **`utcTimestamp`**: Dart `DateTime.now().toUtc().toString()` format — `YYYY-MM-DD HH:MM:SS.ffffffZ` (e.g. `2026-12-07 15:30:12.123456Z`).
- **`regNoOrNull`**: Literal `"null"` during `login` and `submitOtp` (before OTP completes); student's `regNo` on all subsequent signed-in calls.

### 2.4 Four Request Transport Modes

| Mode | Endpoints | Request Format | Response Format |
|---|---|---|---|
| **A — Encrypted JSON Body** | `appLogin` (`login`, `submitOtp`, `resendOtp`, `resetOtp`) | JSON body: `{"encData": aesEncrypt(jsonEncode(payload))}` | Base64 AES -> JSON |
| **B — Encrypted HTTP Header** | `setMpin`, `validateMpin` | Extra header `encData: aesEncrypt(jsonEncode(payload))`, JSON body: `{}` | Base64 AES -> JSON |
| **C — Plaintext JSON Body** | All other signed-in JSON endpoints | Plaintext JSON body (include `"applNo": "<studentApplicationNumber>"`) | Base64 AES -> JSON |
| **D — Multipart Form Data** | `sendMessageToProctor`, `postGrievanceForm` | `multipart/form-data` with fields + optional `file` | Base64 AES -> JSON |

### 2.5 Minimal Reference Client Helper (Pseudocode / Python)

```python
import base64, json
from datetime import datetime, timezone
from cryptography.hazmat.primitives import padding as sym_pad, serialization
from cryptography.hazmat.primitives.asymmetric import padding as asym_pad
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

AES_KEY = b"Da&%TbyFUC5Ku6wr"
AES_IV  = b"P2x4y@9bJCm9vD8Z"
RSA_PUB = serialization.load_pem_public_key(
    b"-----BEGIN PUBLIC KEY-----\n"
    b"MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCtM/kdbTfVBW0DGYZT8SQ3Wew5\n"
    b"my77YwwG+M3hmwsePC/gId61YrxeQC15bqCZhglMTWe6oCd7L3E1E59nlSPKrXyL\n"
    b"xr1s8kiY7PPVafSnR+b0c7yfFj9ZZsbD/FWA8uzAd/mFGZ8PBJrSdo8ahkD3qI2K\n"
    b"eUpJnv5FDvN4QMp/kQIDAQAB\n"
    b"-----END PUBLIC KEY-----\n"
)

def aes_encrypt(text: str) -> str:
    p = sym_pad.PKCS7(128).padder()
    padded = p.update(text.encode()) + p.finalize()
    enc = Cipher(algorithms.AES(AES_KEY), modes.CBC(AES_IV)).encryptor()
    return base64.b64encode(enc.update(padded) + enc.finalize()).decode()

def aes_decrypt(b64_ct: str) -> str:
    dec = Cipher(algorithms.AES(AES_KEY), modes.CBC(AES_IV)).decryptor()
    padded = dec.update(base64.b64decode(b64_ct.strip())) + dec.finalize()
    u = sym_pad.PKCS7(128).unpadder()
    return (u.update(padded) + u.finalize()).decode()

def rsa_encrypt(text: str) -> str:
    return base64.b64encode(RSA_PUB.encrypt(text.encode(), asym_pad.PKCS1v15())).decode()

def build_headers(api_key: str = "", reg_no: str | None = None) -> dict:
    ts = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S.%f") + "Z"
    return {
        "content-type": "application/json; charset=UTF-8",
        "S-API-KEY": api_key,
        "S-KEY-USER": rsa_encrypt(f"{ts}|{reg_no or 'null'}|vitian"),
    }
```

### 2.6 Common Error & Session Expiration Envelope

Many endpoints optionally return standard status fields alongside or instead of data:
- `result`: `"1"` or `"success"` on success; error message string (e.g. `"Invalid Parameter"`, `"Service unavailable"`) on failure.
- `service_issue` / `serviceIssue`: truthy / non-null when backend service is degraded.
- `expireFlag`: truthy when session is expired (app shows `"Invalid request / Session Expired. Please login again."` and returns to sign-in).
- HTTP non-200 or decrypt failure -> app shows `"Service unavailable. Please try later"`.

---

## 3. Authentication & Session Flow (8 Operations)

```
1. POST /login/vitian/appLogin  (Mode A, encryption="login")
     -> Save regNo + applNo (studentApplicationNumber)
     -> Server emails 6-digit OTP

2. POST /login/vitian/appLogin  (Mode A, encryption="submitOtp", userName=<regNo from step 1>)
     -> Save urlPath ("api/vitian/"), apiKey (response.data), regNo
     -> NOTE: S-KEY-USER still uses "null" on this call!

3. POST /{urlPath}setMpin       (Mode B, encData header, {"mpin": "6-digits"})
     -> Required once if mpinFlag != "1"

4. POST /{urlPath}validateMpin  (Mode B, encData header, {"mpin": "6-digits", "biometricFlag": "false"})
     -> Subsequent app unlocks

5. All signed-in calls -> POST https://mobileapp.vitap.ac.in/{urlPath}<op> (Mode C or D)
```

### 3.1 Password Sign-In (`login`) — **Live-verified**
- **URL:** `POST https://mobileapp.vitap.ac.in/login/vitian/appLogin` | **Mode:** A (`encData` JSON body)
- **Headers:** `S-API-KEY: ""`, `S-KEY-USER` with `null`
- **Inner Request JSON:**
  ```json
  {
    "encryption": "login",
    "userEnc": "<rsaEncrypt(username + ':' + password)>",
    "deviceType": "android",
    "fcmToken": "<non-empty string>",
    "mobile": ""
  }
  ```
- **Decrypted Response JSON:**
  ```json
  {
    "code": null,
    "message": null,
    "studentApplicationNumber": "string",
    "studentName": "string",
    "result": "1",
    "otpMsg": "OTP has been sent successfully to your registered email address.",
    "regNo": "string",
    "mandatoryCheck": false,
    "mobileNumber": "string",
    "urlPath": null,
    "mpinFlag": null,
    "data": null,
    "mpinExpireMessage": null
  }
  ```

### 3.2 Submit OTP (`submitOtp`) — **Live-verified**
- **URL:** `POST https://mobileapp.vitap.ac.in/login/vitian/appLogin` | **Mode:** A (`encData` JSON body)
- **Headers:** `S-API-KEY: ""`, `S-KEY-USER` with `null`
- **Inner Request JSON:**
  ```json
  {
    "userName": "<exact regNo returned by step 3.1>",
    "encryption": "submitOtp",
    "otpText": "<6-digit OTP>",
    "deviceType": "android",
    "fcmToken": "<same fcmToken>",
    "mobile": ""
  }
  ```
  > **Critical quirk:** Passing the raw user-typed login string if it differs from `regNo` (e.g., case or alternate ID) returns `{"result": ""}`. Always pass the exact `regNo` returned by step 3.1.
- **Decrypted Response JSON:**
  ```json
  {
    "result": "1",
    "regNo": "string",
    "urlPath": "api/vitian/",
    "data": "<S-API-KEY token>",
    "mpinFlag": "string | null",
    "img": "string | null"
  }
  ```

### 3.3 Resend OTP (`resendOtp`) — **Static-verified**
- **URL:** `POST https://mobileapp.vitap.ac.in/login/vitian/appLogin` | **Mode:** A
- **Inner Request JSON:** `{ "userName": "<regNo>", "encryption": "resendOtp", "otpText": " ", "deviceType": "android", "fcmToken": "<token>", "mobile": "" }`
- **Response:** Standard auth envelope (`result: "1"`, `otpMsg`).

### 3.4 Reset OTP (`resetOtp`) — **Static-verified**
- **URL:** `POST https://mobileapp.vitap.ac.in/login/vitian/appLogin` | **Mode:** A
- **Inner Request JSON:** `{ "userName": "<regNo>", "encryption": "resetOtp", "deviceType": "android", "fcmToken": "<token>", "mobile": "" }`
- **Response:** Standard auth envelope (`result: "1"`).

### 3.5 Set MPIN (`setMpin`) — **Live-verified**
- **URL:** `POST /api/vitian/setMpin` | **Mode:** B (**`encData` HTTP header** + `{}` JSON body)
- **Inner Payload (in `encData` header):** `{ "mpin": "000000" }` *(must be exactly 6 digits)*
- **Response:** `{ "result": "1" }`

### 3.6 Validate MPIN (`validateMpin`) — **Live-verified**
- **URL:** `POST /api/vitian/validateMpin` | **Mode:** B (**`encData` HTTP header** + `{}` JSON body)
- **Inner Payload (in `encData` header):** `{ "mpin": "000000", "biometricFlag": "false" }` *(string `"true"` or `"false"`)*
- **Response:** Standard auth envelope (`result: "1"`, plus nullable `code`, `message`, `mpinExpireMessage`, `mandatoryCheck`).

### 3.7 Refresh FCM Token (`fcmTokenRefresh`) — **Static-verified**
- **URL:** `POST /api/vitian/fcmTokenRefresh` | **Mode:** C
- **Request:** `{ "applNo": "<applNo>", "fcmToken": "<token>" }`
- **Response:** Standard auth envelope (`result`, `message`).

### 3.8 Logout (`logOut`) — **Static-verified**
- **URL:** `POST /api/vitian/logOut` | **Mode:** C
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** Standard auth envelope (`result: "1"`, `logout`, `message`).

---

## 4. Dashboard, Menus & General Info (8 Operations)

All endpoints in Sections 4–9 use `POST https://mobileapp.vitap.ac.in/api/vitian/<name>` and **Mode C (Plaintext JSON body, AES-encrypted response)** unless explicitly marked **Mode D (Multipart)**.

### 4.1 `dashboardFromAcademicsWithDA` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "imageFlag": "false" }` *(pass `"true"` to include base64 student photo in `img`)*
- **Response:**
  ```json
  {
    "timeTable": [
      {
        "classStartTime": "hh:mm AM",
        "classEndTime": "hh:mm AM",
        "roomNumber": "string",
        "courseTitle": "string",
        "courseType": "string",
        "slotName": "string",
        "attendanceSlot": "string"
      }
    ],
    "biometric_log": [
      {
        "registerNumber": "string",
        "bioMetricId": 0,
        "recordTimeStamp": "dd-MM-yyyy HH:mm:ss",
        "roomNumber": "string",
        "statusDescription": "Biometric recorded"
      }
    ],
    "digital_assignment_upload_status": {
      "message": "string",
      "digitalAssignment": [
        {
          "courseTitle": "string",
          "courseType": "string",
          "optionTitle": "string",
          "lastDate": "string",
          "semesterSubId": "string",
          "classId": "string",
          "markModeCode": "string",
          "uploadStatus": "string",
          "uploadLogTimeStamp": "string"
        }
      ]
    },
    "popupMessage": [],
    "viewCourseFlag": "optional",
    "img": "optional base64"
  }
  ```

### 4.2 `mainMenuPageForTesting` & 4.3 `quickMenuDashboardPage` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response (both):**
  ```json
  {
    "menuList": [
      {
        "title": "string",
        "id": 0,
        "icon": "string (e.g. 'academics', 'receipt')",
        "color": null,
        "subList": [
          { "title": "string", "id": 0, "icon": "string" }
        ]
      }
    ]
  }
  ```

### 4.4 `biometricLog` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "registerNumber": "<regNo>", "fromDate": "dd-MM-yyyy", "toDate": "dd-MM-yyyy" }`
- **Response:** **Root JSON array** (not wrapped in an object):
  ```json
  [
    {
      "registerNumber": "string",
      "bioMetricId": 0,
      "recordTimeStamp": "dd-MM-yyyy HH:mm:ss",
      "roomNumber": "string",
      "statusDescription": "Biometric recorded"
    }
  ]
  ```

### 4.5 `myNotificationDt` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "pageCount": 1 }`
- **Response:** `{ "notificationDetail": [ { "appMessage": "string", "logTimeStamp": "string" } ] }`

### 4.6 `mySpotLightDt` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "spotlightDetail": [
      {
        "category": "COE",
        "listData": [
          {
            "spotlightDetailId": "string",
            "spotlightTypeId": null,
            "displayType": "FileLink | UrlLink",
            "displayTitle": "string",
            "url": "string",
            "displayCategory": "string",
            "spotlightType": "string"
          }
        ]
      }
    ]
  }
  ```

### 4.7 `getSpotlightFile` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "spotlightDetailId": "<id>" }`
- **Response:** `{ "fileName": "string", "fileType": "application/pdf", "fileContent": "<base64>" }` *(client parser also checks lowercase `filetype` as fallback)*

### 4.8 `contactUsDt` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "centerDetails": [
      {
        "contactDescription": "string",
        "description": "string",
        "officeContactNo": "string | null",
        "officeEmailId": "string"
      }
    ]
  }
  ```

---

## 5. Academics (27 Operations)

### 5.1 `getSemesterList` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "semesterList": [
      {
        "semesterSubId": "string (e.g. 'AP2026272')",
        "semesterDescription": "string",
        "semesterDescriptionShort": "string",
        "semesterId": 0,
        "startDate": "dd-MM-yyyy",
        "endDate": "dd-MM-yyyy",
        "extensionDate": "dd-MM-yyyy",
        "timeTablePatternId": 0,
        "timeTablePatternDescription": "string",
        "studentFeedbackPatternId": 0,
        "facultyFeedbackPatternId": 0,
        "graduateYear": 2026,
        "status": 0,
        "statusDescription": "Open"
      }
    ]
  }
  ```

### 5.2 `allDayTimetable` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** `timeTable` is a map keyed by 3-letter weekday (`"MON"`..`"SAT"`, omitting days without classes):
  ```json
  {
    "currentDay": "MON",
    "timeTable": {
      "TUE": [
        {
          "weekDayId": 0,
          "weekDay": "TUE",
          "classSlot": null,
          "classStartTime": "hh:mm AM",
          "classEndTime": "hh:mm AM",
          "roomNumber": "string",
          "courseId": "string",
          "courseCode": "string | null",
          "courseTitle": "string",
          "courseType": "ETH | ELA | TH | LO | EPJ",
          "classId": "string",
          "semesterSubId": "string",
          "timeTablePatternId": 0,
          "classGroupId": "string",
          "slotName": "string",
          "attendanceSlot": "string",
          "totalStudentUnits": 0,
          "totalUnits": 0,
          "attendancePercentage": 0,
          "remainingUnits": 0,
          "remainingDays": 0
        }
      ]
    }
  }
  ```

### 5.3 `attendanceView` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "viewAttendanceCal": [
      {
        "semesterSubId": "string",
        "classGroupId": "string",
        "courseId": "string",
        "courseCode": "string",
        "courseTitle": "string",
        "courseType": "ETH",
        "classId": "string",
        "slotName": "string",
        "attendanceSlot": "string",
        "patternId": 0,
        "totalStudentUnits": 0,
        "totalUnits": 0,
        "attendancePercentage": 0,
        "remainingUnits": 0,
        "remainingDays": 0,
        "numberOfUnits": 0
      }
    ]
  }
  ```

### 5.4 `acadAttendanceCalculator` (Day-by-Day Attendance Detail) — **Live-verified**
- **Request:**
  ```json
  {
    "applNo": "<applNo>",
    "semesterSubId": "string",
    "classId": "string",
    "attendanceSlot": "string",
    "patternId": 0,
    "courseId": "string",
    "courseType": "string",
    "classGrpId": "<classGroupId from attendanceView>"
  }
  ```
- **Response:**
  ```json
  {
    "attendanceDetail": [
      {
        "attendanceDate": "dd-MM-yyyy",
        "attendanceDay": "string",
        "attendanceSlot": "string",
        "classUnit": 1,
        "classTime": "hh:mm PM - hh:mm PM",
        "attendanceStatus": "P | A | O",
        "attendanceStatusDescription": "Present",
        "className": "string"
      }
    ]
  }
  ```

### 5.5 `studentRegisteredCourse` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "coursePage": [
      {
        "erpId": "string",
        "empName": "string",
        "courseType": "ELA",
        "courseTitle": "string",
        "roomNumber": "string",
        "semesterSubId": "string",
        "classId": "string",
        "attendanceSlot": "string",
        "slotName": "string",
        "classGroupId": "string",
        "empEMailId": "string",
        "empCentreDescription": "string",
        "empDesignationDescription": "string",
        "empCabin": "string",
        "courseCode": "string",
        "courseId": "string"
      }
    ]
  }
  ```

### 5.6 `courseOfferedView` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "registrationSlot": "string",
    "semesterDesc": "string",
    "courseList": [
      {
        "course_code": "string",
        "course_name": "string",
        "course_type": "string",
        "credits": "string",
        "slot": "string",
        "venue": "string",
        "faculty_name": "string",
        "school_code": "string",
        "course_category": "string"
      }
    ]
  }
  ```

### 5.7 `facultyCourseData` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "semesterSubId": "string", "courseId": "string", "courseType": "string" }`
- **Response:** `{ "facultyDetails": [ { "name": "string", "empId": "string", "school": "string" } ] }`

### 5.8 `materialsByEmployeeId` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "semesterSubId": "string", "courseType": "string", "courseId": "string", "empId": "string", "pageNumber": 1 }`
- **Response:**
  ```json
  {
    "materialDetails": [
      {
        "materialId": 0,
        "materialName": "string",
        "date": "yyyy-MM-dd HH:mm:ss.SSS",
        "materialType": "File",
        "materialUrl": "string",
        "classId": "string",
        "fileId": 0
      }
    ]
  }
  ```

### 5.9 `materialByFileId` — **Static-verified**
- **Request:** `{ "applNo": "<applNo>", "fileName": "string", "semesterSubId": "string", "classId": "string", "empId": "string", "file": "<fileId>" }`
- **Response:** `{ "fileName": "string", "fileContent": "<base64>" }`

### 5.10–5.14 Digital Assignments
| Endpoint | Status | Request (plus `applNo`) | Response |
|---|---|---|---|
| `digitalAssignmentDueDateDataView` | **Live** | `classId`, `semesterSubId` | `{ "assignmentDetail": [{ "optionNumber", "markModeCode", "optionTitle", "lastDate" ("dd-MM-yyyy") }] }` |
| `daUploadedDetailedData` | **Live** | `classId`, `semesterSubId`, `markModeCode`, `courseType` | `{ "assignmentUploadDetail": { "maxMark": int, "weightage": int, "title": str, "studentLastUpdatedOn": ISO-8601\|null, "epjtitle": str\|null, "fileName": str\|null, "fileType": str\|null, "fileContent": base64\|null, "result": str, "studentAssignLog": bool, "facultyAssignLog": bool, "otpSendFlag": bool, "titleEnableFlag": bool } }` |
| `daQuestionDownload` | **Static** | `classId`, `semesterSubId`, `markModeCode` | Same `assignmentUploadDetail` with `fileName`, `fileType`, `fileContent` (base64) |
| `daUploadOtp` | **Static** | `classId`, `semesterSubId`, `markModeCode` | `{ "assignmentUploadDetail": { "result": "success", ... } }` |
| `daUpload` | **Static** | `classId`, `semesterSubId`, `markModeCode`, `studDaUpload` (base64), `courseType`, `fileName`, `fileType` (mime), `deviceType`: `"android"`, `generateOtp`, `assignmentDesc` | `{ "assignmentUploadDetail": { "result": "success", ... } }` *(max 4 MB; pdf/doc/docx/xls/xlsx)* |

### 5.15 `activeSemMarkView` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** Dynamic root map keyed by semester label (e.g., `"Fall Semester 2026-27"`):
  ```json
  {
    "<Semester Title>": [
      {
        "semesterSubId": "string",
        "courseCode": "string",
        "courseTitle": "string",
        "courseType": "ETH",
        "classNbr": "string",
        "slotName": "string",
        "courseSystem": "FFCS",
        "studentMarkList": [
          {
            "semstrDetailsSemesterSubId": "string",
            "courseAllocationClassId": "string",
            "markModeCode": "string",
            "stdntslgndtlsRegisterNumber": "string",
            "marksGiven": 0,
            "studentStatus": "string",
            "markTitle": "string",
            "maxMark": "string",
            "weightagePercent": 0,
            "weightageMarkView": 0.0,
            "remark": "string"
          }
        ]
      }
    ]
  }
  ```

### 5.16 `examScheduleView` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** Dynamic root map keyed by exam type (`"CAT1"`, `"CAT2"`, `"FAT"`):
  ```json
  {
    "CAT1": [
      {
        "courseCode": "string",
        "courseTitle": "string",
        "courseType": "ETH",
        "classId": "string",
        "slot": "string",
        "examDate": "dd-MMM-yyyy",
        "examSession": "string",
        "examTime": "hh:mm PM - hh:mm PM",
        "venue": "string",
        "seatNo": "string (format: '<seatNo>/<rowCol>/<reportingTime>', e.g. '70/R7C10/01:30 PM')"
      }
    ]
  }
  ```

### 5.17 `cgpaView` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "data": {
      "registerNo": "string",
      "creditRegistered": "string",
      "creditEarned": "string",
      "totalArrear": "string",
      "totalCourse": "string",
      "sgradeCount": "string",
      "aGradeCount": "string",
      "bGradeCount": "string",
      "cGradeCount": "string",
      "dGradeCount": "string",
      "eGradeCount": "string",
      "fGradeCount": "string",
      "nGradeCount": "string",
      "pgmSpecId": 0,
      "cgpa": "string"
    }
  }
  ```

### 5.18 `gradeDetailsBySemId` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "semesterSubId": "string" }`
- **Response:**
  ```json
  {
    "gradeView": [
      {
        "courseId": "string",
        "courseCode": "string",
        "courseTitle": "string",
        "genericCourseType": "TH",
        "genericCourseTypeStr": "TH",
        "courseType": "TH",
        "courseMode": "CBL",
        "courseSystem": "FFCS",
        "L": 0, "T": 0, "P": 0, "J": 0, "C": 0,
        "gradingType": "RG",
        "grandTotal": 0.0,
        "grade": "string"
      }
    ]
  }
  ```

### 5.19 `gradePageMarkBySemIdCourseId` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "semesterSubId": "string", "courseId": "string" }`
- **Response:**
  ```json
  {
    "gradeView": [
      {
        "course_type": "Theory Only",
        "total": "string",
        "mark_details": [
          {
            "marksGiven": 0.0,
            "studentStatus": "string",
            "markTitle": "string",
            "maxMark": "string",
            "weightagePercent": 0,
            "weightageMarkView": 0.0,
            "remark": ""
          }
        ]
      }
    ]
  }
  ```

### 5.20 `studentCurriculumDetail` & 5.21 `curriculumCourseDetail` — **Live-verified**
- **`studentCurriculumDetail`**: Request `{ "applNo": "<applNo>" }` -> `{ "year": 2024, "progSpecId": 146, "curriculumList": [{ "courseCategory": "PC", "description": "string", "creditMaximum": "string" }] }`
- **`curriculumCourseDetail`**: Request `{ "applNo": "<applNo>", "courseCategory": "PC", "year": 2024, "progSpecId": 146 }` -> `{ "courseList": [{ "courseBasketId": "string", "code": "string", "title": "string", "credit": "string", "status": "string" }] }`

### 5.22–5.24 Academic Calendar (`calendarYearMonth`, `calendarEvents`, `getAcadCalBySem`)
- **`calendarYearMonth`** (**Live-verified**): Request `{ "applNo": "<applNo>" }` -> `{ "yearMonth": { "2025": [12], "2026": [1..12], "2027": [1..4] } }`
- **`calendarEvents`** (**Live-verified**): Request `{ "applNo": "<applNo>", "year": "2026", "month": "10" }` -> `{ "academicCalendar": [{ "calendarDate": "yyyy-MM-dd", "semesterDescription": "string", "classGroupDescription": "string", "description": "string", "remarks": "string" }] }`
- **`getAcadCalBySem`** (**Static-verified**): Request `{ "applNo": "<applNo>", "semesterSubId": "string" }` -> `{ "calOverViewData": [{ "activityId", "shortDescription", "description", "startTimestamp", "endTimestamp", "extensionTimestamp" }] }`

### 5.25 `myClassFacultyMsg` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** `{ "studentClassMsg": [{ "message": "string", "postedTimeStamp": "string", "courseTitle": "string", "courseType": "string", "employeeName": "string" }] }`

### 5.26 `getAdditionalLearningData` & 5.27 `getCourseCatalogData` — **Static-verified**
- **`getAdditionalLearningData`**: Request `{ "applNo": "<applNo>", "type": "<minor/honor code>" }`
- **`getCourseCatalogData`**: Request `{ "applNo": "<applNo>", "typeCode": "<code string>" }`
- **Response (both):** `{ "additionalLearningData": [{ "code": "string", "codeDescription": "string", "credits": "string" }] }`

---

## 6. People, Profile & Mentor / Proctor (11 Operations)

| # | Endpoint | Status | Request (plus `applNo`) | Response Schema |
|---|---|---|---|---|
| 6.1 | `myProfileInfo` | **Live** | *(none)* | `{ "school", "gender", "studentName", "program", "description", "img": str\|null, "mobileNo": str\|null, "email": str\|null, "applNo", "regNo": str\|null }` |
| 6.2 | `proctorDetail` | **Live** | *(none)* | `{ "employeeId", "firstName", "vitEmailId", "designation", "cabin", "mobileNumber", "school", "empImage"?: base64 }` |
| 6.3 | `proctorMeetingSemList` | **Live** | *(none)* | `{ "semesterList": [{ "semesterSubId", "semesterDescription" }] }` |
| 6.4 | `proctorMeetingHistory` | **Live** | `semesterSubId` | `{ "MeetingHistory": [{ "meetDate" ("dd-MMM-yyyy"), "reason", "meetingType" }] }` |
| 6.5 | `proctorMessage` | **Live** | *(none)* | `{ "proctorMessage": [{ "employeeId", "message", "expiryDate", "postedDate", "firstName" }] }` |
| 6.6 | `myHodDeanInfoDetails` | **Live** | *(none)* | `{ "hodInfo": { "name", "designation", "cabin", "email", "image": base64 }, "deanInfo": { "name", "designation", "cabin", "email", "image": base64 } }` |
| 6.7 | `getStudentCounselor` | **Live** | *(none)* | `{ "data": [{ "name", "designation", "email", "phone": int, "image": base64\|null }] }` |
| 6.8 | `getStudentWelfareAdData` | **Live** | *(none)* | `{ "data": [{ "name", "additionalRole", "school", "email", "phone", "image": base64\|null, "splRole" }] }` |
| 6.9 | `allVitFaculty` | **Live** | `pageCount` (int, 15/page) | `{ "allFaculty": [{ "empId", "empName", "empEMailId", "empCabin", "empCentreCode", "empDesginationDescription", "empImage": base64 }] }` |
| 6.10 | `searchFaculty` | **Live** | `pageCount` (int), `searchKey` | Same `allFaculty` array *(note literal typo `empDesginationDescription`)* |
| 6.11 | `getFacultyImage` | **Live** | `facultyParamType`: `<erpId>` | `{ "img": "<base64>" }` |

---

## 7. Hostel (10 Operations)

### 7.1 `viewHostellerInfo` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** `{ "buildingBlock", "roomNumber", "roomCapacity", "roomCategory", "messDescription", "caterName", "buildingType", "buildingDescription", "allotmentDescription" }`

### 7.2 `getHostelLeaveType` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:** `{ "viewHostelLeaveType": [{ "leaveCode": "GL", "description": "string" }] }`

### 7.3 `studentHostelLeaveHistory` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>", "position": "1" | "2" }` (`"1"` = pending/active status, `"2"` = past history)
- **Response:** `{ "leaveStatus": [...] }` (`position="1"`) or `{ "leaveHistory": [...] }` (`position="2"`):
  ```json
  {
    "leaveId": "string",
    "visitingPlace": "string",
    "reason": "string",
    "description": "string",
    "leaveFromDate": "dd-MMM-yyyy hh:mm AM",
    "leaveToDate": "dd-MMM-yyyy hh:mm PM",
    "statusDescription": "string",
    "remarks": "string",
    "statusId": "string"
  }
  ```

### 7.4 `hostelLeaveApply` — **Static-verified**
- **Request:** `{ "applNo", "leaveCode", "leaveReason", "visitingPlace", "leaveFromDate", "leaveToDate", "leaveFromTime", "leaveToTime" }`
- **Response:** `{ "hostelLeaveApply": "SUCCESSFUL", "status": "1", "result": "string" }`

### 7.5–7.10 Late Hour Requests (Static-verified)
| Endpoint | Request (plus `applNo`) | Response Schema |
|---|---|---|
| `hostelLateHourRequestVenue` | *(none)* | `{ "venueList": [{ "venueId", "venueName", "venueType", "venueSubType" }], "academicBlock": [{ "blockID", "blockName" }], "workRelatedTime": [{ "eventId", "eventName", "fromTime", "toTime" }] }` |
| `hostelLHRAcademicBlockRoom` | `buildingId` | `{ "academicRooms": [{ "roomNumber": "string" }] }` |
| `hostelLateHourRequestPending` | `pageCount` (int), `position`: `"1"` | `{ "lateHourHistory": [{ "venue", "eventType", "details", "appliedTo", "fromDate", "toDate", "fromToTime", "status", "lateHourId" }], "status", "message", "result" }` |
| `hostelLateHourRequestHistory` | `pageCount` (int), `position`: `"2"` | Same `lateHourHistory` wrapper |
| `hostelLHRRequestFormSave` | `applicationNumber`, `appliedTo`, `fromDate`, `toDate`, `fromTime`, `toTime`, `ipAddress`, `lateHourEventId`, `details`, `venue`, `roomTypeId`, `buildingId` | Same `lateHourHistory` wrapper |
| `lateHouReqCancel` *(literal spelling)* | `lateHourId`, `ipAddress` | Same `lateHourHistory` wrapper |

---

## 8. Chat (9 Operations)

### 8.1 `getChatPartnerList` — **Live-verified**
- **Request:** `{ "applNo": "<applNo>" }`
- **Response:**
  ```json
  {
    "proctorId": "string",
    "partnerList": [
      {
        "userId": "string",
        "unreadCount": 0,
        "lastMessageTime": "string",
        "lastMessage": "string",
        "latestSenderId": "string",
        "lastMessageStatus": 0,
        "threadId": 0,
        "chatSource": "string",
        "group": false,
        "participants": [],
        "fileName": "string | null",
        "fileType": "string | null"
      }
    ]
  }
  ```

### 8.2–8.7 Conversation Sync & History
All 6 return:
```json
{
  "threadId": 0,
  "status": 0,
  "messageStatuses": { "<chatId>": 1 },
  "conversationList": [
    {
      "chatId": 0,
      "senderId": "string",
      "receiverId": "string",
      "messageText": "string",
      "logTimestamp": "ISO-8601",
      "deliveryStatus": 0,
      "deliveredTimestamp": "string | null",
      "readTimestamp": "string | null",
      "editedTimestamp": "string | null",
      "replyToChatId": "int | null",
      "replyToMessageText": "string | null",
      "replyToSenderId": "string | null",
      "fileId": "string | null",
      "fileName": "string | null",
      "fileType": "string | null",
      "attachmentId": "int | null",
      "localPath": "string | null",
      "replyFileId": "string | null",
      "replyFileName": "string | null",
      "replyFileType": "string | null",
      "replyAttachmentId": "int | null",
      "previousChatId": "int | null"
    }
  ]
}
```

| Endpoint | Status | Request Fields (plus `applNo`) |
|---|---|---|
| `getChatConversationData` | **Live** | `receiverId` |
| `getChatConversationNewerData` | **Static** | `receiverId`, `afterChatId`, `chatIds` (int[]) |
| `getChatConversationOlderData` | **Static** | `receiverId`, `beforeTime` (ISO-8601) |
| `getSingleChatConversationSpecificData` | **Static** | `receiverId`, `targetChatId` |
| `getGroupChatConversationNewerData` | **Static** | `threadId`, `afterChatId`, `chatIds` (int[]) |
| `getGroupChatConversationSpecificData` | **Static** | `threadId`, `targetChatId` |

### 8.8 `sendMessageToProctor` — **Static-verified (Mode D: `multipart/form-data`)**
- **Headers:** `S-API-KEY`, `S-KEY-USER`, `Content-Type: multipart/form-data`
- **Form Parts:**
  - `data` (JSON string): `{ "messageText", "chatType": "T", "chatSource": "Vitian-Chat | Vitian Group Chat", "targetUsers": ["<userId>"], "isGroup": false, "logIpaddress": "string", "previousChatId": null, "replyToChatId": null, "threadId"?: int }`
  - `file` (optional binary, max 2 MB)
- **Response:** `{ "result": "Success", "chatId": 0 }`

### 8.9 `getFileById` — **Static-verified**
- **Request:** `{ "applNo": "<applNo>", "fileId": "string" }`
- **Response:** `{ "id", "chatId", "attachmentId", "fileName", "fileType", "fileSize", "fileContent": "<base64>", "logUserId", "logTimeStamp", "logIpAddress" }`

---

## 9. Grievance (4 Operations)

| # | Endpoint | Mode / Status | Request (plus `applNo` for Mode C) | Response Schema |
|---|---|---|---|---|
| 9.1 | `getCategoryList` | Mode C / **Static** | *(none)* | `{ "resolvedCount": int, "pendingCount": int, "isHostel": bool, "menu": [{ "id", "name", "bgColor", "iconName", "submenu": [...] }] }` |
| 9.2 | `getPostTrackingScreeenDataByStud` *(literal 3 e's)* | Mode C / **Live** | *(none)* | `{ "grievanceData": [{ "categoryId", "assignTo", "categoryType", "ipAddress", "logUserId", "lockStatus", "subCategoryId", "subCategoryName", "categoryName", "parentId", "categoryLevel", "categoryData", "grievanceStatus", "grievanceId", "createdTaskDate", "remarks", "fileId" }] }` |
| 9.3 | `postGrievanceForm` | Mode D / **Static** | Multipart fields: `mainCategory`, `mainCategoryId`, `subCategory`, `remarks`, `locationType`, optional `file` | `{ "result": "success" }` |
| 9.4 | `getUploadedDocumetById` *(literal `Documet`)* | Mode C / **Static** | `documentId` | `{ "id", "grievanceId", "fileName", "fileType", "fileSize", "fileContent": "<base64>" }` |

---

## 10. UI Screen-to-Endpoint Map (Quick Reference for Building Your UI)

| UI Screen / Feature | Primary Endpoint(s) |
|---|---|
| Sign-In / OTP / MPIN | `appLogin` (`login`, `submitOtp`, `resendOtp`, `resetOtp`), `setMpin`, `validateMpin`, `logOut` |
| Home Dashboard | `dashboardFromAcademicsWithDA`, `quickMenuDashboardPage`, `mainMenuPageForTesting` |
| Full Timetable | `allDayTimetable` (cached in official app's `VitianLocalDB`) |
| Attendance Summary & Calculator | `attendanceView` -> tap course -> `acadAttendanceCalculator` |
| Marks (Current Semester) | `activeSemMarkView` |
| Exam Schedule (CAT1 / CAT2 / FAT) | `examScheduleView` (split `seatNo` on `/` for `seat / rowCol / reportingTime`) |
| CGPA & Semester Grades | `cgpaView`, `getSemesterList` -> `gradeDetailsBySemId` -> `gradePageMarkBySemIdCourseId` |
| Course Page & Materials | `studentRegisteredCourse`, `facultyCourseData`, `materialsByEmployeeId` -> `materialByFileId` |
| Digital Assignments | `studentRegisteredCourse` -> `digitalAssignmentDueDateDataView` -> `daUploadedDetailedData`, `daQuestionDownload`, `daUploadOtp`, `daUpload` |
| Curriculum | `studentCurriculumDetail` -> `curriculumCourseDetail` |
| Courses Offered / Registration | `courseOfferedView` (cached in `VitianLocalDB`) |
| Academic Calendar | `calendarYearMonth` -> `calendarEvents`, `getAcadCalBySem` |
| Faculty Directory & Class Messages | `allVitFaculty`, `searchFaculty`, `getFacultyImage`, `myClassFacultyMsg` |
| Profile & Biometric Log | `myProfileInfo`, `biometricLog` |
| Mentor / Proctor | `proctorDetail`, `proctorMeetingSemList` -> `proctorMeetingHistory`, `proctorMessage` |
| HOD / Dean / Counsellors / SWF / Contact | `myHodDeanInfoDetails`, `getStudentCounselor`, `getStudentWelfareAdData`, `contactUsDt` |
| Spotlight & Notifications | `mySpotLightDt` -> `getSpotlightFile`, `myNotificationDt` |
| Hostel Info, Leave & Late Hour | `viewHostellerInfo`, `getHostelLeaveType`, `studentHostelLeaveHistory`, `hostelLeaveApply`, `hostelLateHourRequestVenue`, `hostelLHRAcademicBlockRoom`, `hostelLateHourRequestPending`, `hostelLateHourRequestHistory`, `hostelLHRRequestFormSave`, `lateHouReqCancel` |
| Proctor / Group Chat | `getChatPartnerList`, `getChatConversationData`, `getChatConversationNewerData`, `getChatConversationOlderData`, `getSingleChatConversationSpecificData`, `getGroupChatConversationNewerData`, `getGroupChatConversationSpecificData`, `sendMessageToProctor`, `getFileById` |
| Grievances | `getCategoryList`, `getPostTrackingScreeenDataByStud`, `postGrievanceForm`, `getUploadedDocumetById` |

---

## 11. Local Caching & On-Device Storage (Official App Reference)

In the official app, 4 endpoints cache their encrypted response inside `VitianDB.db` (`VitianLocalDB(id INTEGER PRIMARY KEY, encryptedData TEXT, lastDate INTEGER)`):
- `allDayTimetable`
- `courseOfferedView`
- `mainMenuPageForTesting`
- `quickMenuDashboardPage`

Chat messages are cached locally in `chat.db` (`conversation` table matching the `conversationList` item columns in Section 8), and local class/DA reminders are stored in `class_time_reminders` and `assignment_reminders`.

---

## 12. Excluded Payment Endpoints

Intentionally omitted from this spec (9 endpoints):
`pendingPayments`, `paymentProcessView`, `walletHistory`, `walletPaymentProcessView`, `paymentInitiated`, `paymentStatusandCheckUpdate`, `paymentWalletAdjustment`, `viewReceiptData`, `downloadReceipt`.
